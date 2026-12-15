use krilla::{
    Document,
    color::rgb,
    geom::{PathBuilder, Point, Rect},
    num::NormalizedF32,
    page::PageSettings,
    paint::Fill,
    surface::Surface,
    text::{Font, TextDirection},
};

const PAGE_WIDTH: f32 = 595.28;
const PAGE_HEIGHT: f32 = 841.89;
const MAX_PAGES: usize = 500;
const LEFT: f32 = 44.0;

fn rect(surface: &mut Surface<'_>, x: f32, y: f32, w: f32, h: f32, color: rgb::Color) {
    let Some(rect) = Rect::from_xywh(x, y, w, h) else {
        return;
    };
    let mut builder = PathBuilder::new();
    builder.push_rect(rect);
    let Some(path) = builder.finish() else { return };
    surface.set_fill(Some(Fill {
        paint: color.into(),
        opacity: NormalizedF32::ONE,
        rule: Default::default(),
    }));
    surface.draw_path(&path);
    surface.set_fill(None);
}

fn header(
    surface: &mut Surface<'_>,
    font: &Font,
    heading: &str,
    footer: &str,
    accent: rgb::Color,
    number: usize,
) {
    let navy = rgb::Color::new(19, 31, 61);
    rect(surface, 0.0, 0.0, 596.0, 57.0, navy);
    surface.set_fill(Some(Fill {
        paint: rgb::Color::new(255, 255, 255).into(),
        opacity: NormalizedF32::ONE,
        rule: Default::default(),
    }));
    surface.draw_text(
        Point::from_xy(LEFT, 35.89),
        font.clone(),
        20.0,
        heading,
        false,
        TextDirection::Auto,
    );
    rect(surface, 0.0, 57.0, 596.0, 5.0, accent);
    rect(
        surface,
        32.0,
        771.89,
        531.0,
        38.0,
        rgb::Color::new(251, 249, 242),
    );
    surface.set_fill(Some(Fill {
        paint: navy.into(),
        opacity: NormalizedF32::ONE,
        rule: Default::default(),
    }));
    let label = format!("{footer}  |  {number}");
    surface.draw_text(
        Point::from_xy(LEFT, 794.89),
        font.clone(),
        8.0,
        &label,
        false,
        TextDirection::Auto,
    );
    surface.set_fill(None);
}

pub(super) fn draw(
    doc: &mut Document,
    font: &Font,
    heading: &str,
    footer: &str,
    accent: [u8; 3],
    lines: &[(String, f32)],
) -> Option<()> {
    let accent = rgb::Color::new(accent[0], accent[1], accent[2]);
    let mut next = 0;
    for number in 1..=MAX_PAGES {
        let mut page = doc.start_page_with(PageSettings::from_wh(PAGE_WIDTH, PAGE_HEIGHT)?);
        let mut surface = page.surface();
        header(&mut surface, font, heading, footer, accent, number);
        surface.set_fill(Some(Fill {
            paint: rgb::Color::new(19, 31, 61).into(),
            ..Default::default()
        }));
        let mut y = PAGE_HEIGHT - 750.;
        while let Some((text, size)) = lines.get(next) {
            if y > PAGE_HEIGHT - 92. {
                break;
            }
            if !text.is_empty() {
                surface.draw_text(
                    Point::from_xy(LEFT, y),
                    font.clone(),
                    *size,
                    text,
                    false,
                    TextDirection::Auto,
                );
            }
            y += size + 7.;
            next += 1;
            if *size == 16. && lines.get(next).is_some_and(|(_, size)| *size == 10.) {
                y += 15.;
            }
        }
        surface.finish();
        page.finish();
        if next == lines.len() {
            return Some(());
        }
    }
    None
}
