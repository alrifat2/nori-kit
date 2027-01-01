#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WifiSecurity {
    Open,
    Wep,
    Personal,
    Enterprise,
}

pub fn join_code(name: &str, password: &str, security: WifiSecurity) -> Option<String> {
    let kind = match security {
        WifiSecurity::Open => "nopass",
        WifiSecurity::Wep => "WEP",
        WifiSecurity::Personal => "WPA",
        WifiSecurity::Enterprise => return None,
    };
    let needs_password = security != WifiSecurity::Open;
    if name.is_empty() || (needs_password && password.is_empty()) {
        return None;
    }
    let password = if needs_password {
        format!("P:{};", escaped(password))
    } else {
        String::new()
    };
    Some(format!("WIFI:T:{kind};S:{};{password};", escaped(name)))
}

pub fn written_details(name: &str, password: &str, security: WifiSecurity) -> Option<String> {
    let password = match security {
        WifiSecurity::Open => "None",
        WifiSecurity::Enterprise => return None,
        WifiSecurity::Wep | WifiSecurity::Personal => password,
    };
    (!name.is_empty() && !password.is_empty())
        .then(|| format!("Wi-Fi Name: {name}\nPassword: {password}"))
}

fn escaped(text: &str) -> String {
    let mut escaped = String::new();
    for letter in text.chars() {
        if matches!(letter, '\\' | ';' | ',' | ':' | '"') {
            escaped.push('\\');
        }
        escaped.push(letter);
    }
    escaped
}

#[cfg(test)]
#[path = "wifi_test.rs"]
mod tests;
