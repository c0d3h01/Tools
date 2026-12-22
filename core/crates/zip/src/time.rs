//! DOS date and time as stored in ZIP headers.

/// A timestamp with DOS precision (years 1980..=2107, even seconds).
///
/// Values are kept as read; a damaged header can hold an impossible date such
/// as month 0, which is passed through rather than rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DateTime {
    /// Year, 1980..=2107.
    pub year: u16,
    /// Month, 1..=12.
    pub month: u8,
    /// Day of the month, 1..=31.
    pub day: u8,
    /// Hour, 0..=23.
    pub hour: u8,
    /// Minute, 0..=59.
    pub minute: u8,
    /// Second, 0..=58 (DOS stores two-second steps).
    pub second: u8,
}

impl Default for DateTime {
    /// 1980-01-01 00:00:00, the earliest DOS time; the writer's default so
    /// output is reproducible.
    fn default() -> Self {
        DateTime {
            year: 1980,
            month: 1,
            day: 1,
            hour: 0,
            minute: 0,
            second: 0,
        }
    }
}

impl DateTime {
    /// Decodes the DOS `(date, time)` pair.
    pub fn from_dos(date: u16, time: u16) -> Self {
        DateTime {
            year: 1980 + (date >> 9),
            month: ((date >> 5) & 15) as u8,
            day: (date & 31) as u8,
            hour: (time >> 11) as u8,
            minute: ((time >> 5) & 63) as u8,
            second: ((time & 31) * 2) as u8,
        }
    }

    /// Encodes as a DOS `(date, time)` pair. Out-of-range fields are clamped
    /// (years before 1980 become 1980, after 2107 become 2107; odd seconds
    /// round down).
    pub fn to_dos(self) -> (u16, u16) {
        let year = self.year.clamp(1980, 2107) - 1980;
        let date = (year << 9) | ((self.month.min(15) as u16) << 5) | self.day.min(31) as u16;
        let time = ((self.hour.min(31) as u16) << 11) | ((self.minute.min(63) as u16) << 5) | (self.second.min(63) as u16 / 2);
        (date, time)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dos_round_trip() {
        let t = DateTime {
            year: 2026,
            month: 12,
            day: 16,
            hour: 13,
            minute: 45,
            second: 58,
        };
        let (d, tm) = t.to_dos();
        assert_eq!(DateTime::from_dos(d, tm), t);
        assert_eq!(DateTime::default().to_dos(), (0x0021, 0));
        let odd = DateTime { second: 59, ..t };
        assert_eq!(DateTime::from_dos(odd.to_dos().0, odd.to_dos().1).second, 58);
    }
}
