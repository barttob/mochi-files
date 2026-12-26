//! Draws the window's looks with sample data into PNG files: the quickest way to see a change, and what the tests
//! below paint at every scale.

use std::rc::Rc;

use files_window::view::{self, Frame, Letters};
use mochi_glaze::Scheme;
use mochi_windows::paint::{TextMeasurer, render_png};

use crate::args::Render;

const SIZES: [(&str, f32, f32); 2] = [("wide", 1080.0, 700.0), ("narrow", 480.0, 520.0)];

pub fn run(options: &Render) -> Result<(), String> {
    std::fs::create_dir_all(&options.out).map_err(|error| error.to_string())?;
    let theme = mochi_look::sample(if options.light { Scheme::Light } else { Scheme::Dark });
    let measure = TextMeasurer::new().map_err(|error| error.to_string())?;
    let letters = Rc::<Letters>::default();
    for (name, ops) in view::setup::samples(&theme, &measure) {
        let ((width, height), path) = (view::setup::SIZE, options.out.join(format!("{name}.png")));
        let back = Some(theme.palette.surface.with_alpha(255));
        render_png(&ops, width, height, options.scale, back, &path).map_err(|error| error.to_string())?;
        println!("{}", path.display());
    }
    let settings = files_window::settings::samples(&theme, &measure).into_iter();
    let settings = settings.map(|look| (files_window::settings::SIZE, look));
    let sizes =
        files_window::sizes::samples(&theme, &measure).into_iter().map(|look| (files_window::sizes::SIZE, look));
    for ((width, height), (name, ops)) in settings.chain(sizes) {
        let path = options.out.join(format!("{name}.png"));
        let back = Some(theme.palette.surface.with_alpha(255));
        render_png(&ops, width, height, options.scale, back, &path).map_err(|error| error.to_string())?;
        println!("{}", path.display());
    }
    for (name, state) in view::samples() {
        for (size, width, height) in SIZES {
            let mut state = state.clone();
            let strip = view::strip(width, height);
            state.fit(strip.h);
            state.widen(view::list_width(&state, (width, height)));
            let (scale, date) = (options.scale, view::sample_date);
            let (hover, caption, letters) = (None, None, letters.clone());
            let frame = Frame { width, height, scale, maximised: false, active: true, hover, caption, date, letters };
            let look = view::look(&state, &frame, &theme, &measure).flat(strip);
            let path = options.out.join(format!("{name}-{size}.png"));
            let back = Some(theme.palette.surface.with_alpha(255));
            render_png(&look, width, height, scale, back, &path).map_err(|error| error.to_string())?;
            println!("{}", path.display());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_look_paints_at_every_scale() {
        for (scale, light) in [(1.0, false), (1.5, true), (2.0, false)] {
            let out = std::env::temp_dir().join(format!("mochi-files-render-{}-{scale}", std::process::id()));
            run(&Render { light, scale, out: out.clone() }).unwrap();
            assert_eq!(std::fs::read_dir(&out).unwrap().count(), view::samples().len() * SIZES.len() + 9);
            std::fs::remove_dir_all(&out).unwrap();
        }
    }
}
