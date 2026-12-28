//! Names of days and months, written out.

use crate::calendar::Date;

pub fn month_long(month: u8) -> &'static str {
    const NAMES: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    NAMES[(month.clamp(1, 12) - 1) as usize]
}

pub fn weekday_long(date: Date) -> &'static str {
    const NAMES: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
    NAMES[date.weekday() as usize]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_a_date_out() {
        let date = Date { year: 2026, month: 12, day: 28 };
        assert_eq!((weekday_long(date), month_long(date.month)), ("Monday", "December"));
        assert_eq!(month_long(0), "January");
    }
}
