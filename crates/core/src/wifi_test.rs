use super::*;

#[test]
fn codes_carry_the_name_password_and_security() {
    assert_eq!(
        join_code("Home", "sunny day", WifiSecurity::Personal).unwrap(),
        "WIFI:T:WPA;S:Home;P:sunny day;;"
    );
    assert_eq!(
        join_code("Old", "12345", WifiSecurity::Wep).unwrap(),
        "WIFI:T:WEP;S:Old;P:12345;;"
    );
    assert_eq!(
        join_code("Cafe", "unused", WifiSecurity::Open).unwrap(),
        "WIFI:T:nopass;S:Cafe;;"
    );
}

#[test]
fn special_letters_are_escaped() {
    assert_eq!(
        join_code(r#"A;B"C"#, r"p\a:s,s", WifiSecurity::Personal).unwrap(),
        r#"WIFI:T:WPA;S:A\;B\"C;P:p\\a\:s\,s;;"#
    );
}

#[test]
fn nothing_is_made_until_everything_is_known() {
    assert_eq!(join_code("", "password", WifiSecurity::Personal), None);
    assert_eq!(join_code("Home", "", WifiSecurity::Personal), None);
    assert_eq!(
        join_code("Work", "password", WifiSecurity::Enterprise),
        None
    );
}

#[test]
fn details_are_written_once_name_and_password_are_known() {
    assert_eq!(
        written_details("Home", "sunny; day", WifiSecurity::Personal).as_deref(),
        Some("Wi-Fi Name: Home\nPassword: sunny; day")
    );
    assert_eq!(
        written_details("Cafe", "", WifiSecurity::Open).as_deref(),
        Some("Wi-Fi Name: Cafe\nPassword: None")
    );
    assert_eq!(written_details("Home", "", WifiSecurity::Personal), None);
    assert_eq!(
        written_details("", "sunny day", WifiSecurity::Personal),
        None
    );
    assert_eq!(
        written_details("Work", "secret", WifiSecurity::Enterprise),
        None
    );
}
