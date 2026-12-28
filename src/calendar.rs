//! Date arithmetic for the month view.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Date {
    pub year: i32,
    /// 1-12.
    pub month: u8,
    pub day: u8,
}

impl Date {
    /// Days since 1 January 1970 (Howard Hinnant's algorithm).
    pub fn day_number(self) -> i64 {
        let y = self.year as i64 - (self.month <= 2) as i64;
        let era = y.div_euclid(400);
        let year_of_era = y.rem_euclid(400);
        let month = (self.month as i64 + 9) % 12;
        let day_of_year = (153 * month + 2) / 5 + self.day as i64 - 1;
        era * 146_097 + year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year - 719_468
    }

    /// 0 is Sunday.
    pub fn weekday(self) -> u8 {
        (self.day_number() + 4).rem_euclid(7) as u8
    }

    pub fn days_in_month(self) -> u8 {
        let first = Date { day: 1, ..self };
        let next = match self.month {
            12 => Date { year: self.year + 1, month: 1, day: 1 },
            m => Date { month: m + 1, ..first },
        };
        (next.day_number() - first.day_number()) as u8
    }
}

/// The cells of a month: (day, column 0-6, row 0-5).
pub fn month_cells(date: Date, first_weekday: u8) -> impl Iterator<Item = (u8, u8, u8)> {
    let lead = (Date { day: 1, ..date }.weekday() + 7 - first_weekday % 7) % 7;
    (1..=date.days_in_month()).map(move |day| (day, (lead + day - 1) % 7, (lead + day - 1) / 7))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(year: i32, month: u8, day: u8) -> Date {
        Date { year, month, day }
    }

    #[test]
    fn known_dates() {
        assert_eq!(date(1970, 1, 1).day_number(), 0);
        assert_eq!(date(2000, 3, 1).day_number(), 11_017);
        assert_eq!(date(2026, 12, 28).weekday(), 1);
        assert_eq!(date(2024, 2, 29).weekday(), 4);
        assert_eq!(date(1999, 12, 31).weekday(), 5);
    }

    #[test]
    fn month_lengths() {
        let days = |y, m| date(y, m, 15).days_in_month();
        assert_eq!([days(2024, 2), days(2026, 2), days(2100, 2), days(2000, 2)], [29, 28, 28, 29]);
        assert_eq!([days(2026, 12), days(2026, 4), days(2026, 1)], [31, 30, 31]);
    }

    #[test]
    fn month_grid_follows_the_first_weekday() {
        // December 2026 starts on a Tuesday.
        let cell = |first, day| month_cells(date(2026, 12, 1), first).find(|c| c.0 == day).unwrap();
        assert_eq!(cell(0, 1), (1, 2, 0));
        assert_eq!(cell(1, 1), (1, 1, 0));
        assert_eq!(cell(6, 1), (1, 3, 0));
        assert_eq!(cell(0, 31), (31, 4, 4));
        // The longest layout needs six rows and never more.
        assert_eq!(month_cells(date(2026, 8, 1), 0).last(), Some((31, 1, 5)));
        for m in 1..=12 {
            for first in 0..7 {
                assert!(month_cells(date(2026, m, 1), first).all(|c| c.1 < 7 && c.2 < 6));
            }
        }
    }
}
