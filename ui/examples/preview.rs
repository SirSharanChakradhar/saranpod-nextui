// Renders Now Playing styles + glass text + battery + music icon to PNGs (for checking on a PC).
use saranpod_ui::gfx::{self, Align, F, Fonts, Gfx};
use saranpod_ui::ipc::{Song, State};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (fonts, cover, out) = (&a[1], &a[2], &a[3]);
    let mut g = Gfx::new(Fonts::load(fonts));
    let art = gfx::decode(&std::fs::read(cover).unwrap(), 600).unwrap();
    let bg = gfx::backdrop(&art);
    let sys = saranpod_ui::sys::Sys::new();
    let st = State {
        song: Some(Song { id: "1".into(), title: "Good Days".into(), artist: "SZA".into(), album: "SOS".into(), cover: "c".into(), suffix: "flac".into(), duration: 241, starred: true }),
        next: Some(Song { title: "Blue hour".into(), artist: "Lena Ortiz".into(), ..Default::default() }),
        index: 2, count: 12, playing: true, position: 83.0, duration: 241.0, loaded: 0.7, ..Default::default()
    };
    let words = ["Tholi velugula thalupulu theravaga", "Vidhinikamaarchaga varamulu kosaraga raa", "Idi kalakaadu nizamani okapari", "Gaganame dhigi bhuvikedhuraina", "Hrudayamu tholi parichayamuna", "Magidi magidi", "Nee kosame naa prathi kshanam"];
    saranpod_ui::nowplaying::preview_lyrics("1", words.iter().enumerate().map(|(i, w)| (i as i64 * 20000, w.to_string())).collect());
    for style in 0..saranpod_ui::nowplaying::STYLES.len() {
        let np = saranpod_ui::nowplaying::Np { st: &st, art: Some(&art), bg: Some(&bg), accent: gfx::RED, badge: "Lossless".into() };
        let _ = saranpod_ui::nowplaying::draw(&mut g, &sys, style, &np);
        save(&g, &format!("{out}/np{style}.png"));
    }
    g.blit(&bg);
    g.glass_text(F::Bold, 50.0, "Widgets", 48.0, 126.0, 0xffffffff, Align::Left);
    g.glass_text(F::Bold, 120.0, "4:16", 512.0, 330.0, 0xff9be3d6, Align::Center);
    for (i, p) in [8u32, 48, 93].iter().enumerate() {
        g.battery(100.0 + i as f32 * 120.0, 470.0, *p, false, 0xffffffff);
    }
    g.battery(460.0, 470.0, 64, true, 0xffffffff);
    g.music_app_icon(600.0, 420.0, 112.0);
    g.music_app_icon(760.0, 440.0, 60.0);
    g.text(F::Semi, 29.0, "4:16", 48.0, 600.0, 0xffffffff, Align::Left);
    g.wifi(200.0, 590.0, true, 0xffffffff);
    save(&g, &format!("{out}/bits.png"));
}
fn save(g: &Gfx, p: &str) {
    let mut b = g.px.data().to_vec();
    b.chunks_exact_mut(4).for_each(|p| p[3] = 255);
    image::RgbaImage::from_raw(g.px.width(), g.px.height(), b).unwrap().save(p).unwrap();
}
