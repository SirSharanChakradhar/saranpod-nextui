// Renders mixed-script song titles to a PNG to check the font fallbacks.
use saranpod_ui::gfx::{Align, F, Fonts, Gfx};
fn main() {
    let mut g = Gfx::new(Fonts::load(&std::env::args().nth(1).unwrap()));
    g.fill(0xff1c1c20);
    let lines = ["ฉันรักเธอ — Thai song title", "เพลงรักที่ไม่มีวันสิ้นสุด", "నువ్వే నువ్వే (Telugu)", "तुम ही हो (Hindi)", "Live While We're Young"];
    for (i, l) in lines.iter().enumerate() {
        g.text(if i % 2 == 0 { F::Bold } else { F::Med }, 40.0, l, 40.0, 90.0 + i as f32 * 80.0, 0xffffffff, Align::Left);
    }
    let w = g.fonts.width(F::Bold, 40.0, lines[0]);
    g.text(F::Med, 20.0, &format!("width {w:.0}"), 40.0, 700.0, 0x99ffffff, Align::Left);
    g.maybe_shot();
}
