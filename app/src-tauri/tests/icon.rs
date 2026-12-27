//! Layers of `icons/icon.ico` (SPEC-14 §4.11).

#![allow(clippy::unwrap_used)]

#[test]
fn icon_has_every_layer_without_a_background() {
    let file: &[u8] = include_bytes!("../icons/icon.ico");
    let icon = ico::IconDir::read(std::io::Cursor::new(file)).unwrap();
    let layers = icon.entries();
    let sizes: Vec<_> = layers.iter().map(|l| (l.width(), l.height())).collect();
    assert_eq!(sizes, [16, 20, 24, 32, 40, 48, 64, 256].map(|s| (s, s)));
    for layer in layers {
        let size = layer.width();
        assert_eq!(layer.bits_per_pixel(), 32, "{size}");
        assert_eq!(layer.is_png(), size == 256, "{size}");
        let image = layer.decode().unwrap();
        let alpha: Vec<_> = image
            .rgba_data()
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| p[3])
            .collect();
        let side = size as usize;
        for corner in [0, side - 1, side * (side - 1), side * side - 1] {
            assert_eq!(alpha[corner], 0, "{size}: the corner {corner}");
        }
        assert!(alpha.contains(&0xFF), "{size}: nothing is drawn");
    }
}
