//! 덮개, 전원, 온도, 잠자기 방지 상태를 읽는다.

use std::ffi::{CStr, c_char};
use std::io;

use core_foundation::base::{
    CFAllocatorRef, CFRelease, CFType, CFTypeRef, TCFType, kCFAllocatorDefault,
};
use core_foundation::boolean::CFBoolean;
use core_foundation::dictionary::CFMutableDictionaryRef;
use core_foundation::string::{CFString, CFStringRef};
use objc2_foundation::{NSProcessInfo, NSProcessInfoThermalState};

use crate::policy::Thermal;

#[derive(Clone, Copy, Debug)]
pub struct Reading {
    pub lid_closed: bool,
    pub on_ac: bool,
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

pub fn read() -> io::Result<Reading> {
    let root = PowerRoot::open()?;
    Ok(Reading {
        // 덮개가 없는 맥에는 이 값이 없다. 열린 것으로 본다.
        lid_closed: root.flag("AppleClamshellState").unwrap_or(false),
        sleep_disabled: root.flag("SleepDisabled").unwrap_or(false),
        on_ac: on_ac()?,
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

fn on_ac() -> io::Result<bool> {
    // SAFETY: 종류 문자열은 Get 규칙이라 스냅샷을 놓기 전에 복사(retain)한다.
    unsafe {
        let snapshot = IOPSCopyPowerSourcesInfo();
        if snapshot.is_null() {
            return Err(io::Error::other("전원 정보를 읽을 수 없음"));
        }
        let kind = IOPSGetProvidingPowerSourceType(snapshot);
        let on_ac = !kind.is_null() && CFString::wrap_under_get_rule(kind) == "AC Power";
        CFRelease(snapshot);
        Ok(on_ac)
    }
}

fn thermal() -> Thermal {
    match NSProcessInfo::processInfo().thermalState() {
        NSProcessInfoThermalState::Critical => Thermal::Critical,
        NSProcessInfoThermalState::Serious => Thermal::Serious,
        _ => Thermal::Ok,
    }
}
