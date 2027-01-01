//! The clock's words and the calendar.

use super::*;

/// How large the month's calendar under a panel's clock is, in points.
pub fn calendar_size() -> egui::Vec2 {
    egui::vec2(268.0, 262.0)
}

/// The days of a month as a calendar lays them out: weeks from Monday
/// to Sunday, each place a day of the month or nothing.
pub fn month_grid(year: i16, month: i8) -> Vec<[Option<i8>; 7]> {
    let Ok(first) = jiff::civil::Date::new(year, month, 1) else {
        return Vec::new();
    };
    let lead = first.weekday().to_monday_zero_offset() as usize;
    let days = first.days_in_month() as usize;
    let mut weeks = Vec::new();
    let mut week = [None; 7];
    for day in 0..days {
        let place = (lead + day) % 7;
        week[place] = Some(day as i8 + 1);
        if place == 6 || day + 1 == days {
            weeks.push(week);
            week = [None; 7];
        }
    }
    weeks
}

/// The month before or after one (`by`: -1 or 1).
pub fn month_by(year: i16, month: i8, by: i8) -> (i16, i8) {
    let months = i32::from(year) * 12 + i32::from(month) - 1 + i32::from(by);
    (
        months.div_euclid(12) as i16,
        months.rem_euclid(12) as i8 + 1,
    )
}

/// The calendar under a panel's clock: the month `shown` (a year and a
/// month, which its arrows change), a week in a row from Monday on,
/// today marked. It is to be looked at: nothing in it is chosen.
pub fn calendar(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    today: jiff::civil::Date,
    shown: &mut (i16, i8),
) {
    const MONTHS: [&str; 12] = [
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
    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(palette.surface)
                .inner_margin(egui::Margin::same(10)),
        )
        .show(ui, |ui| {
            let (year, month) = *shown;
            let wide = ui.available_width();
            // The month and its year, with an arrow at each side; a
            // press on the name is back at today's.
            let (line, _) = ui.allocate_exact_size(egui::vec2(wide, 28.0), egui::Sense::hover());
            let arrow = |ui: &mut egui::Ui, at: egui::Rect, sign: &str| -> bool {
                let response = ui.interact(at, ui.scope_id().with(sign), egui::Sense::click());
                if response.hovered() {
                    ui.painter()
                        .rect_filled(at, 6, palette.text.gamma_multiply(0.10));
                }
                ui.painter().text(
                    at.center(),
                    egui::Align2::CENTER_CENTER,
                    sign,
                    egui::FontId::proportional(14.0),
                    palette.text,
                );
                response.clicked()
            };
            let side = egui::vec2(28.0, 28.0);
            if arrow(
                ui,
                egui::Rect::from_min_size(line.min, side),
                icons::CARET_LEFT,
            ) {
                *shown = month_by(year, month, -1);
            }
            if arrow(
                ui,
                egui::Rect::from_min_size(egui::pos2(line.right() - 28.0, line.top()), side),
                icons::CARET_RIGHT,
            ) {
                *shown = month_by(year, month, 1);
            }
            let name = egui::Rect::from_min_max(
                egui::pos2(line.left() + 32.0, line.top()),
                egui::pos2(line.right() - 32.0, line.bottom()),
            );
            let back = ui.interact(name, ui.scope_id().with("month"), egui::Sense::click());
            if back.clicked() {
                *shown = (today.year(), today.month());
            }
            ui.painter().text(
                name.center(),
                egui::Align2::CENTER_CENTER,
                format!("{} {year}", MONTHS[(month.clamp(1, 12) - 1) as usize]),
                egui::FontId::proportional(14.0),
                palette.text,
            );
            ui.add_space(4.0);
            let cell = egui::vec2(wide / 7.0, 28.0);
            // The days of the week, Monday first.
            let (row, _) = ui.allocate_exact_size(egui::vec2(wide, 22.0), egui::Sense::hover());
            for (place, day) in ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"]
                .iter()
                .enumerate()
            {
                ui.painter().text(
                    egui::pos2(row.left() + cell.x * (place as f32 + 0.5), row.center().y),
                    egui::Align2::CENTER_CENTER,
                    *day,
                    egui::FontId::proportional(11.5),
                    palette.muted,
                );
            }
            for week in month_grid(year, month) {
                let (row, _) =
                    ui.allocate_exact_size(egui::vec2(wide, cell.y), egui::Sense::hover());
                for (place, day) in week.iter().enumerate() {
                    let Some(day) = day else {
                        continue;
                    };
                    let centre =
                        egui::pos2(row.left() + cell.x * (place as f32 + 0.5), row.center().y);
                    let is_today =
                        (today.year(), today.month(), today.day()) == (year, month, *day);
                    if is_today {
                        ui.painter().circle_filled(centre, 12.0, palette.accent);
                    }
                    ui.painter().text(
                        centre,
                        egui::Align2::CENTER_CENTER,
                        day.to_string(),
                        egui::FontId::proportional(13.0),
                        if is_today {
                            theme::readable(egui::Color32::BLACK, palette.accent, 4.5)
                        } else if place >= 5 {
                            palette.muted
                        } else {
                            palette.text
                        },
                    );
                }
            }
        });
}

/// The time as a format of the `strftime` kind writes it. A format that
/// is not one shows as it is written.
pub(super) fn clock_text(format: &str, now: &jiff::ZonedDateTime) -> String {
    // The signs that stand for several others are written out, as the
    // clock has always written them.
    let mut whole = String::with_capacity(format.len());
    let mut signs = format.chars();
    while let Some(sign) = signs.next() {
        if sign != '%' {
            whole.push(sign);
            continue;
        }
        match signs.next() {
            Some('c') => whole.push_str("%a %b %e %H:%M:%S %Y"),
            Some('x') => whole.push_str("%m/%d/%y"),
            Some('X') => whole.push_str("%H:%M:%S"),
            Some('v') => whole.push_str("%e-%b-%Y"),
            Some('+') => whole.push_str("%Y-%m-%dT%H:%M:%S%:z"),
            Some('Z') => whole.push_str("%:z"),
            Some(other) => {
                whole.push('%');
                whole.push(other);
            }
            None => whole.push('%'),
        }
    }
    let mut said = String::new();
    if std::fmt::Write::write_fmt(&mut said, format_args!("{}", now.strftime(&whole))).is_err() {
        said = format.to_string();
    }
    said
}
