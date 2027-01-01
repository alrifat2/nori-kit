#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Color {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
}

impl Color {
    pub fn from_shares(red: f64, green: f64, blue: f64) -> Self {
        let channel = |share: f64| (share.clamp(0.0, 1.0) * 255.0).round() as u8;
        Self {
            red: channel(red),
            green: channel(green),
            blue: channel(blue),
        }
    }

    pub fn hex(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.red, self.green, self.blue)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_become_hex_codes() {
        assert_eq!(Color::from_shares(1.0, 0.5, 0.0).hex(), "#FF8000");
        assert_eq!(Color::from_shares(-0.2, 1.3, 0.04).hex(), "#00FF0A");
    }
}
