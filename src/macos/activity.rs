//! 앱 절전(App Nap) 막기.

use objc2::rc::Retained;
use objc2::runtime::{NSObjectProtocol, ProtocolObject};
use objc2_foundation::{NSActivityOptions, NSProcessInfo, NSString};

/// 화면이 꺼져 있어도 상태 확인이 제때 돌게 한다. 돌려준 값을 쥐고 있는 동안 유효하다.
/// 이 설정만으로는 맥의 잠자기를 막지 않는다.
#[must_use]
pub fn prevent_app_nap() -> Retained<ProtocolObject<dyn NSObjectProtocol>> {
    NSProcessInfo::processInfo().beginActivityWithOptions_reason(
        NSActivityOptions::UserInitiatedAllowingIdleSystemSleep,
        &NSString::from_str("덮개와 전원 상태 확인"),
    )
}
