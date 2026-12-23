//! What the license's subscription includes: 1 is ArgentWin, 2 adds
//! ArgentFast and 3 adds ExeOptimizer. The shell keeps the last answer of the
//! license server here for the Settings program; each companion program
//! still checks the license itself.

use windows::{
    Win32::System::Registry::{
        HKEY_CURRENT_USER, REG_DWORD, RRF_RT_REG_DWORD, RegGetValueW, RegSetKeyValueW,
    },
    core::{PCWSTR, w},
};

const KEY: PCWSTR = w!(r"Software\Argent\ArgentWin");
const VALUE: PCWSTR = w!("Plan");

/// The plan a subscription of the license panel stands for.
#[must_use]
pub fn from_subscription(name: &str) -> u32 {
    match name.replace(' ', "").to_ascii_lowercase().as_str() {
        "sub3" => 3,
        "sub2" => 2,
        _ => 1,
    }
}

/// The saved plan; 1 when there is none.
#[must_use]
pub fn get() -> u32 {
    let mut plan = 0u32;
    let mut size = 4u32;
    // SAFETY: The buffer holds the four bytes its size says.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            KEY,
            VALUE,
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut plan).cast()),
            Some(&mut size),
        )
    };
    if status.is_ok() { plan.clamp(1, 3) } else { 1 }
}

/// Saves `plan` for [`get`].
pub fn set(plan: u32) {
    // SAFETY: The value is four bytes, as its size says.
    let status = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            KEY,
            VALUE,
            REG_DWORD.0,
            Some((&raw const plan).cast()),
            4,
        )
    };
    if status.is_err() {
        crate::log::line("plan not saved: registry");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subscriptions_name_their_plan() {
        assert_eq!(from_subscription("sub1"), 1);
        assert_eq!(from_subscription("Sub 2"), 2);
        assert_eq!(from_subscription("SUB3"), 3);
        assert_eq!(from_subscription("default"), 1);
    }
}
