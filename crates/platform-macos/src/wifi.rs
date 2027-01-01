use std::{io, ptr};

use nori_core::wifi::WifiSecurity;
use objc2::rc::{Retained, autoreleasepool};
use objc2_core_wlan::{
    CWInterface, CWKeychainDomain, CWKeychainFindWiFiPassword, CWSecurity, CWWiFiClient,
};
use objc2_foundation::NSData;

const NOT_FOUND: i32 = -25_300;
const CANCELLED: i32 = -128;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WifiNetwork {
    pub name: Option<String>,
    pub security: WifiSecurity,
}

pub fn joined_network() -> Option<WifiNetwork> {
    autoreleasepool(|_| {
        let interface = unsafe { CWWiFiClient::sharedWiFiClient().interface() }?;
        if !unsafe { interface.powerOn() } {
            return None;
        }
        Some(WifiNetwork {
            name: name_of(&interface),
            security: security_of(unsafe { interface.security() })?,
        })
    })
}

fn name_of(interface: &CWInterface) -> Option<String> {
    unsafe { interface.ssid() }.map(|name| name.to_string())
}

fn security_of(security: CWSecurity) -> Option<WifiSecurity> {
    Some(match security {
        CWSecurity::None | CWSecurity::OWE | CWSecurity::OWETransition => WifiSecurity::Open,
        CWSecurity::WEP | CWSecurity::DynamicWEP => WifiSecurity::Wep,
        CWSecurity::WPAPersonal
        | CWSecurity::WPAPersonalMixed
        | CWSecurity::WPA2Personal
        | CWSecurity::Personal
        | CWSecurity::WPA3Personal
        | CWSecurity::WPA3Transition => WifiSecurity::Personal,
        CWSecurity::WPAEnterprise
        | CWSecurity::WPAEnterpriseMixed
        | CWSecurity::WPA2Enterprise
        | CWSecurity::Enterprise
        | CWSecurity::WPA3Enterprise => WifiSecurity::Enterprise,
        _ => return None,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SavedPassword {
    Found(String),
    Missing,
    Refused,
}

pub fn saved_password(name: &str) -> io::Result<SavedPassword> {
    autoreleasepool(|_| {
        let name = NSData::with_bytes(name.as_bytes());
        for domain in [CWKeychainDomain::User, CWKeychainDomain::System] {
            let mut password = ptr::null_mut();
            match unsafe { CWKeychainFindWiFiPassword(domain, &name, &mut password) } {
                0 => {
                    if let Some(password) = unsafe { Retained::retain(password) } {
                        return Ok(SavedPassword::Found(password.to_string()));
                    }
                }
                NOT_FOUND => {}
                CANCELLED => return Ok(SavedPassword::Refused),
                status => {
                    return Err(io::Error::other(format!("keychain error {status}")));
                }
            }
        }
        Ok(SavedPassword::Missing)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_of_security_is_sorted() {
        assert_eq!(security_of(CWSecurity::None), Some(WifiSecurity::Open));
        assert_eq!(
            security_of(CWSecurity::WPA3Transition),
            Some(WifiSecurity::Personal)
        );
        assert_eq!(
            security_of(CWSecurity::WPA2Enterprise),
            Some(WifiSecurity::Enterprise)
        );
        assert_eq!(security_of(CWSecurity::Unknown), None);
    }
}
