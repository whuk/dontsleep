//! 덮개, 전원, 온도, 잠자기 방지 상태를 읽는다.

use std::ffi::{CStr, c_char};
use std::io;

use core_foundation::array::{CFArray, CFArrayRef};
use core_foundation::base::{CFAllocatorRef, CFType, CFTypeRef, TCFType, kCFAllocatorDefault};
use core_foundation::boolean::CFBoolean;
use core_foundation::dictionary::{CFDictionary, CFDictionaryRef, CFMutableDictionaryRef};
use core_foundation::number::CFNumber;
use core_foundation::string::{CFString, CFStringRef};
use objc2_foundation::{NSProcessInfo, NSProcessInfoThermalState};

use crate::policy::{Power, Thermal};

#[derive(Clone, Copy, Debug)]
pub struct Reading {
    pub lid_closed: bool,
    pub power: Power,
    pub thermal: Thermal,
    pub sleep_disabled: bool,
}

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOServiceMatching(name: *const c_char) -> CFMutableDictionaryRef;
    fn IOServiceGetMatchingService(main_port: u32, matching: CFMutableDictionaryRef) -> u32;
    fn IORegistryEntryCreateCFProperty(
        entry: u32,
        key: CFStringRef,
        allocator: CFAllocatorRef,
        options: u32,
    ) -> CFTypeRef;
    fn IOObjectRelease(object: u32) -> i32;
    fn IOPSCopyPowerSourcesInfo() -> CFTypeRef;
    fn IOPSGetProvidingPowerSourceType(snapshot: CFTypeRef) -> CFStringRef;
    fn IOPSCopyPowerSourcesList(snapshot: CFTypeRef) -> CFArrayRef;
    fn IOPSGetPowerSourceDescription(snapshot: CFTypeRef, source: CFTypeRef) -> CFDictionaryRef;
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGGetOnlineDisplayList(max: u32, displays: *mut u32, count: *mut u32) -> i32;
    fn CGDisplayIsBuiltin(display: u32) -> u32;
}

pub fn has_external_display() -> bool {
    let mut displays = [0u32; 16];
    let mut count = 0;
    // SAFETY: 배열 길이를 그대로 넘기고, 채워진 개수만큼만 읽는다.
    unsafe {
        CGGetOnlineDisplayList(displays.len() as u32, displays.as_mut_ptr(), &mut count) == 0
            && displays
                .iter()
                .take(count as usize)
                .any(|&d| CGDisplayIsBuiltin(d) == 0)
    }
}

pub fn sleep_disabled() -> io::Result<bool> {
    Ok(PowerRoot::open()?.flag("SleepDisabled").unwrap_or(false))
}

pub fn read() -> io::Result<Reading> {
    let root = PowerRoot::open()?;
    Ok(Reading {
        // 덮개가 없는 맥에는 이 값이 없다. 열린 것으로 본다.
        lid_closed: root.flag("AppleClamshellState").unwrap_or(false),
        sleep_disabled: root.flag("SleepDisabled").unwrap_or(false),
        power: power()?,
        thermal: thermal(),
    })
}

/// IOKit의 `IOPMrootDomain` 서비스.
struct PowerRoot(u32);

impl PowerRoot {
    fn open() -> io::Result<Self> {
        const NAME: &CStr = c"IOPMrootDomain";
        // SAFETY: 이름은 정적 문자열이고, 매칭 사전의 소유권은 두 번째 호출이 가져간다.
        let service = unsafe { IOServiceGetMatchingService(0, IOServiceMatching(NAME.as_ptr())) };
        if service == 0 {
            return Err(io::Error::other("전원 관리 서비스를 찾을 수 없음"));
        }
        Ok(Self(service))
    }

    fn flag(&self, key: &str) -> Option<bool> {
        let key = CFString::new(key);
        // SAFETY: self.0은 살아 있는 서비스다. 반환값은 Create 규칙에 따라 우리가 소유한다.
        let value = unsafe {
            let raw = IORegistryEntryCreateCFProperty(
                self.0,
                key.as_concrete_TypeRef(),
                kCFAllocatorDefault,
                0,
            );
            if raw.is_null() {
                return None;
            }
            CFType::wrap_under_create_rule(raw)
        };
        value.downcast::<CFBoolean>().map(bool::from)
    }
}

impl Drop for PowerRoot {
    fn drop(&mut self) {
        // SAFETY: open에서 얻은 서비스를 한 번만 놓는다.
        unsafe { IOObjectRelease(self.0) };
    }
}

fn power() -> io::Result<Power> {
    // SAFETY: 스냅샷은 Create 규칙이라 우리가 소유하고, 종류 문자열은 Get 규칙이라 retain한다.
    let (snapshot, kind) = unsafe {
        let raw = IOPSCopyPowerSourcesInfo();
        if raw.is_null() {
            return Err(io::Error::other("전원 정보를 읽을 수 없음"));
        }
        let snapshot = CFType::wrap_under_create_rule(raw);
        let kind = IOPSGetProvidingPowerSourceType(raw);
        if kind.is_null() {
            return Err(io::Error::other("전원 종류를 읽을 수 없음"));
        }
        (snapshot, CFString::wrap_under_get_rule(kind))
    };
    if kind == "AC Power" {
        return Ok(Power::Ac);
    }
    battery_percent(&snapshot)
        .map(Power::Battery)
        .ok_or_else(|| io::Error::other("배터리 잔량을 읽을 수 없음"))
}

fn battery_percent(snapshot: &CFType) -> Option<u8> {
    // SAFETY: 목록은 Create 규칙, 각 전원의 설명은 Get 규칙이다. 목록이 살아 있는 동안만 항목을 쓴다.
    let sources: CFArray<CFType> = unsafe {
        let raw = IOPSCopyPowerSourcesList(snapshot.as_CFTypeRef());
        if raw.is_null() {
            return None;
        }
        CFArray::wrap_under_create_rule(raw)
    };
    sources.iter().find_map(|source| {
        let info: CFDictionary<CFString, CFType> = unsafe {
            let raw = IOPSGetPowerSourceDescription(snapshot.as_CFTypeRef(), source.as_CFTypeRef());
            if raw.is_null() {
                return None;
            }
            CFDictionary::wrap_under_get_rule(raw)
        };
        let get = |key: &str| info.find(CFString::new(key)).map(|value| value.clone());
        if get("Type")?.downcast::<CFString>()? != "InternalBattery" {
            return None; // UPS 등
        }
        let number = |key: &str| get(key)?.downcast::<CFNumber>()?.to_i64();
        percent(number("Current Capacity")?, number("Max Capacity")?)
    })
}

fn percent(current: i64, max: i64) -> Option<u8> {
    if max <= 0 || current < 0 {
        return None;
    }
    Some((current * 100 / max).min(100) as u8)
}

fn thermal() -> Thermal {
    match NSProcessInfo::processInfo().thermalState() {
        NSProcessInfoThermalState::Critical => Thermal::Critical,
        NSProcessInfoThermalState::Serious => Thermal::Serious,
        _ => Thermal::Ok,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_scales_and_rejects_nonsense() {
        assert_eq!(percent(20, 100), Some(20));
        assert_eq!(percent(1000, 5000), Some(20));
        assert_eq!(percent(105, 100), Some(100));
        assert_eq!(percent(10, 0), None);
        assert_eq!(percent(-1, 100), None);
    }
}
