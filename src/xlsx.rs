//! Native Excel export. Keep the clinical review page narrow and the sortable values separate.
use crate::hip::{self, Crops, Opened};
use rust_xlsxwriter::{Format, FormatAlign as Align, FormatBorder, Image, ObjectMovement, Workbook, Worksheet, XlsxError};
use std::path::Path;

const PHOTO: u32 = 340;
const HEIGHT: u32 = 340;
fn fmt(bg: u32, fg: u32) -> Format {
    Format::new()
        .set_font_name("Malgun Gothic")
        .set_font_size(10)
        .set_font_color(fg)
        .set_background_color(bg)
        .set_align(Align::VerticalCenter)
        .set_align(Align::Left)
        .set_indent(1)
}
fn header(sheet: &mut Worksheet, title: &str, widths: &[u32], headers: &[&str]) -> Result<(), XlsxError> {
    sheet.set_name(title)?.set_zoom(90);
    sheet
        .set_column_width_pixels(0, 14)?
        .set_row_height_pixels(1, 35)?
        .set_row_height_pixels(2, 25)?
        .set_row_height_pixels(3, 30)?;
    sheet
        .set_freeze_panes(4, 2)?
        .set_landscape()
        .set_paper_size(9)
        .set_print_fit_to_pages(1, 0);
    sheet.set_repeat_rows(0, 3)?;
    sheet.set_footer("&LDICOMcraft Ortho&R&P / &N");
    let end = widths.len() as u16;
    sheet.merge_range(
        1,
        1,
        1,
        end,
        tr!(
            "DICOMcraft Ortho    /    Hip · Cup 측정 보고서",
            "DICOMcraft Ortho    /    Hip · Cup measurements"
        ),
        &fmt(0x15334B, 0xFFFFFF)
            .set_font_size(14)
            .set_bold()
            .set_border_bottom(FormatBorder::Thin)
            .set_border_bottom_color(0x12847E),
    )?;
    sheet.write_string_with_format(2, 1, title, &fmt(0xDBF3F1, 0x105F5B).set_bold())?;
    sheet.merge_range(
        2,
        2,
        2,
        end,
        tr!(
            "환자 식별정보 포함     ·     X-ray 길이는 확대율 미보정     ·     측정일이 없으면 기록되지 않은 값입니다.",
            "Contains patient identifiers     /     X-ray lengths uncorrected for magnification     /     Blank dates are unknown"
        ),
        &fmt(0xFFF3DA, 0x794708),
    )?;
    let head = fmt(0x20666D, 0xFFFFFF).set_bold();
    for (i, (&w, &s)) in widths.iter().zip(headers).enumerate() {
        let col = i as u16 + 1;
        sheet.set_column_width_pixels(col, w)?.write_string_with_format(3, col, s, &head)?;
    }
    Ok(())
}
fn date(s: &mut Worksheet, row: u32, col: u16, v: &str, f: &Format) -> Result<(), XlsxError> {
    if let Ok(d) = chrono::NaiveDate::parse_from_str(v, "%Y-%m-%d") {
        if d >= chrono::NaiveDate::from_ymd_opt(1900, 3, 1).unwrap() {
            let days = (d - chrono::NaiveDate::from_ymd_opt(1899, 12, 30).unwrap()).num_days();
            s.write_number_with_format(row, col, days as f64, &f.clone().set_num_format("yyyy-mm-dd"))?;
            return Ok(());
        }
    }
    s.write_string_with_format(row, col, v, f)?;
    Ok(())
}
fn geometry(c: &hip::Card) -> String {
    format!(
        "{}   {:.2}\n\n{}   {:.2}\n{}   {:.2}\n\na–b   {}\n\n{}",
        tr!("지름", "Diameter"),
        c.diameter,
        tr!("장축", "Major"),
        c.major,
        tr!("단축", "Minor"),
        c.minor,
        c.distance.map(|x| format!("{x:.2}")).unwrap_or_else(|| "—".into()),
        c.unit
    )
}
fn display(s: &str) -> &str {
    if s.is_empty() {
        "—"
    } else {
        s
    }
}
fn write(path: &Path, files: &[Opened]) -> Result<usize, Box<dyn std::error::Error>> {
    let mut book = Workbook::new();
    let mut review = Worksheet::new();
    let mut data = Worksheet::new();
    let review_name = tr!("영상 검토", "Image review");
    let data_name = tr!("측정 데이터", "Measurements");
    header(
        &mut review,
        review_name,
        &[PHOTO, 162, 195, 108, 149, 203],
        &[
            tr!("측정 부위 · JPG", "Measurement · JPG"),
            tr!("환자 정보", "Patient"),
            tr!("시리즈 및 날짜", "Series and dates"),
            tr!("좌우 · 예각", "Side / angle"),
            tr!("길이 · 영상 기준", "Lengths"),
            tr!("메모 및 파일", "Notes and file"),
        ],
    )?;
    review.set_tab_color(0x117971);
    let cols = [
        tr!("CSV 행", "CSV row"),
        tr!("카드", "Card"),
        tr!("환자 ID", "Patient ID"),
        tr!("이름", "Name"),
        tr!("성별", "Sex"),
        tr!("생년월일", "Birth date"),
        tr!("검사일", "Study date"),
        tr!("측정일", "Measured on"),
        tr!("시리즈명", "Series"),
        tr!("좌우", "Side"),
        tr!("메모", "Note"),
        tr!("예각 (°)", "Angle (°)"),
        tr!("지름", "Diameter"),
        tr!("장축", "Major"),
        tr!("단축", "Minor"),
        "a–b",
        tr!("단위", "Unit"),
        tr!("영상", "Image"),
        tr!("프레임", "Frame"),
        "Cup",
        tr!("HIP 파일명", "HIP file"),
        tr!("원본 파일명", "Source"),
        "JPG",
        tr!("교점 예각 (°)", "Intersection (°)"),
    ];
    header(
        &mut data,
        data_name,
        &[
            110, 85, 150, 156, 80, 125, 125, 130, 234, 86, 440, 120, 116, 106, 106, 100, 84, 85, 90, 84, 242, 225, 369, 150,
        ],
        &cols,
    )?;
    data.set_tab_color(0x366794);
    let mut row = 4u32;
    let mut count = 0;
    let jpg_names = hip::filenames(files);
    for (i, file) in files.iter().enumerate() {
        let entries = file.entries()?;
        let mut crops = Crops::default();
        let p = &file.patient;
        let hip_name = hip::name(&file.path);
        for j in 0..file.data.cards.len().max(1) {
            let card = file.data.cards.get(j);
            let description = card.map(|c| file.series_for(c)).unwrap_or(&p.series);
            let (side, memo, measured) = card.map_or(("", "", ""), |c| (c.circle.side.label(), c.circle.memo.as_str(), c.measured_on()));
            let even = row % 2 == 0;
            let cell = fmt(if even { 0xF1F6FA } else { 0xFFFFFF }, 0x15334B).set_text_wrap();
            let accent = fmt(if even { 0xDBF3F1 } else { 0xEAF8F6 }, 0x105F5B)
                .set_bold()
                .set_indent(0)
                .set_font_size(14)
                .set_align(Align::Center)
                .set_text_wrap();
            let patient = format!(
                "{}\n\nID   {}\n\n{}   {}\n{}   {}",
                display(&p.name),
                display(&p.id),
                tr!("성별", "Sex"),
                display(&p.sex),
                tr!("출생", "DOB"),
                display(&p.birth)
            );
            let source = format!(
                "{}\n\n{}   {}\n{}   {}\n\n{}",
                display(description),
                tr!("검사", "Study"),
                display(&p.study),
                tr!("측정", "Measured"),
                display(measured),
                card.map(|c| format!("{} {}   /   Cup {}", tr!("영상", "Image"), c.image, c.circle.group + 1))
                    .unwrap_or_default()
            );
            let summary = if memo.chars().count() > 160 {
                format!("{}…  ({})", memo.chars().take(150).collect::<String>(), data_name)
            } else {
                display(memo).to_string()
            };
            let note = format!(
                "{}\n\n{}\nCSV {}   /   {} {}",
                summary,
                hip_name,
                i + 2,
                tr!("카드", "Card"),
                if card.is_some() { (j + 1).to_string() } else { "—".into() }
            );
            let lines = |s: &str, n: usize| {
                s.lines()
                    .map(|l| {
                        l.chars()
                            .map(|c| if c.is_ascii() { 1 } else { 2 })
                            .sum::<usize>()
                            .max(1)
                            .div_ceil(n)
                    })
                    .sum::<usize>()
            };
            let h = HEIGHT.max((lines(&note, 22).max(lines(&patient, 18)).max(lines(&source, 21)) * 21 + 22).min(538) as u32);
            review.set_row_height_pixels(row, h)?;
            review.write_string_with_format(row, 2, &patient, &cell.clone().set_bold())?;
            review.write_string_with_format(row, 3, &source, &cell)?;
            review.write_string_with_format(row, 6, &note, &cell)?;
            data.set_row_height_pixels(row, (lines(memo, 53) * 21 + 12).clamp(42, 535) as u32)?;
            data.write_number_with_format(row, 1, (i + 2) as f64, &cell)?;
            for (col, value) in [(3, &p.id), (4, &p.name), (5, &p.sex), (9, description), (21, &hip_name)] {
                data.write_string_with_format(row, col, value, &cell)?;
            }
            for (col, value) in [(6, p.birth.as_str()), (7, p.study.as_str()), (8, measured)] {
                date(&mut data, row, col, value, &cell)?;
            }
            if let Some(c) = card {
                let jpg = crops.render(&entries, c)?;
                let filename = jpg_names[i][j].clone();
                let img = Image::new_from_buffer(&jpg)?;
                let scale = ((PHOTO - 16) as f64 / img.width()).min((HEIGHT - 16) as f64 / img.height());
                let x = (PHOTO - (img.width() * scale).round() as u32) / 2;
                let y = (h - (img.height() * scale).round() as u32) / 2;
                let img = img
                    .set_scale_to_size(PHOTO - 16, HEIGHT - 16, true)
                    .set_object_movement(ObjectMovement::MoveAndSizeWithCells)
                    .set_alt_text(&filename);
                review
                    .write_blank(row, 1, &fmt(0x102233, 0xFFFFFF))?
                    .insert_image_with_offset(row, 1, &img, x, y)?;
                review.write_string_with_format(row, 4, format!("{}\n{} {:.2}°\na–b {}", side, tr!("축", "Axis"), c.ellipse.acute(), c.pair_angle_deg.map(|v| format!("{v:.2}°")).unwrap_or_else(|| "--".into())), &accent)?;
                review.write_string_with_format(row, 5, geometry(c), &cell)?;
                for (col, value) in [
                    (2, (j + 1) as f64),
                    (18, c.image as f64),
                    (19, (c.frame + 1) as f64),
                    (20, (c.circle.group + 1) as f64),
                ] {
                    data.write_number_with_format(row, col, value, &cell)?;
                }
                for (col, value) in [
                    (10, side),
                    (11, memo),
                    (17, c.unit.as_str()),
                    (22, c.source.as_str()),
                    (23, filename.as_str()),
                ] {
                    data.write_string_with_format(row, col, value, &cell)?;
                }
                let number = cell.clone().set_num_format("0.00").set_align(Align::Right);
                for (col, v) in [(12, c.ellipse.acute()), (13, c.diameter), (14, c.major), (15, c.minor)] {
                    data.write_number_with_format(row, col, v, &number)?;
                }
                if let Some(v) = c.pair_angle_deg {
                    data.write_number_with_format(row, 24, v, &number)?;
                }
                if let Some(v) = c.distance {
                    data.write_number_with_format(row, 16, v, &number)?;
                }
                count += 1;
            } else {
                review.write_string_with_format(row, 1, tr!("Cup 측정 없음", "No Cup measurements"), &cell)?;
            }
            row += 1;
        }
    }
    if row > 4 {
        data.autofilter(3, 1, row - 1, cols.len() as u16)?;
    }
    book.push_worksheet(review);
    book.push_worksheet(data);
    hip::atomic(path, &book.save_to_buffer()?)?;
    Ok(count)
}
pub fn export(path: &Path, files: &[Opened]) -> Result<usize, String> {
    write(path, files).map_err(|e| e.to_string())
}
