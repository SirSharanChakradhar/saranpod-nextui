// Renders Liquid glass cards over a photo to a PNG (for checking on a PC).
// usage: liquid <fonts dir> <photo> <out.png>
use saranpod_ui::gfx::{self, Align, F, Fonts, Gfx};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mut g = Gfx::new(Fonts::load(&a[1]));
    let img = gfx::decode(&std::fs::read(&a[2]).unwrap(), 1600).unwrap();
    gfx::set_look("liquid");
    g.image(&img, 0.0, 0.0, gfx::W as f32, gfx::H as f32, 0.0, 1.0);
    g.glass(40.0, 60.0, 250.0, 250.0, 40.0);
    g.glass(320.0, 60.0, 660.0, 250.0, 40.0);
    g.glass(40.0, 340.0, 940.0, 200.0, 40.0);
    g.glass(40.0, 580.0, 120.0, 120.0, 60.0);
    g.glass(190.0, 590.0, 500.0, 100.0, 50.0);
    g.text(F::Bold, 80.0, "4:16", 165.0, 215.0, 0xffffffff, Align::Center);
    g.text(F::Semi, 30.0, "Closer (feat. Halsey)", 360.0, 130.0, 0xffffffff, Align::Left);
    for (i, k) in ["headphones", "earbuds", "speaker", "car", "tv", "bluetooth"].iter().enumerate() {
        g.glyph(k, 400.0 + i as f32 * 90.0, 230.0, 60.0, 0xffffffff);
    }
    let mut b = g.px.data().to_vec();
    b.chunks_exact_mut(4).for_each(|p| p[3] = 255);
    image::RgbaImage::from_raw(g.px.width(), g.px.height(), b).unwrap().save(&a[3]).unwrap();
}
