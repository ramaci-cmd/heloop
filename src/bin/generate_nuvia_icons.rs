use std::fs;
use image::{GenericImageView, Rgba, RgbaImage};

fn main() {
    println!("Generating complete asset suite from user SVG master (user_icon_clean.png)...");

    let icon_512 = image::open("user_icon_clean.png").expect("failed to open user_icon_clean.png").into_rgba8();

    // 1. Save master PNGs
    icon_512.save("assets/icon/icon.png").expect("save assets/icon/icon.png");
    icon_512.save("site/icon-512.png").expect("save site/icon-512.png");
    icon_512.save("assets/branding/notmusic-logo.png").expect("save notmusic-logo.png");
    icon_512.save("assets/icon/mark.png").expect("save assets/icon/mark.png");

    let icon_180 = image::imageops::resize(&icon_512, 180, 180, image::imageops::FilterType::Lanczos3);
    icon_180.save("site/apple-touch-icon.png").expect("save apple-touch-icon.png");

    let icon_192 = image::imageops::resize(&icon_512, 192, 192, image::imageops::FilterType::Lanczos3);
    icon_192.save("site/icon-192.png").expect("save site/icon-192.png");

    let icon_32 = image::imageops::resize(&icon_512, 32, 32, image::imageops::FilterType::Lanczos3);
    icon_32.save("site/favicon-32.png").expect("save favicon-32.png");

    // 2. Generate multi-resolution Windows ICO (256, 128, 64, 48, 32, 16)
    let ico_sizes = [256, 128, 64, 48, 32, 16];
    let mut png_buffers = Vec::new();

    for &size in &ico_sizes {
        let resized_ico = image::imageops::resize(&icon_512, size, size, image::imageops::FilterType::Lanczos3);
        let mut png_bytes = Vec::new();
        let encoder = image::codecs::png::PngEncoder::new(&mut png_bytes);
        image::ImageEncoder::write_image(
            encoder,
            resized_ico.as_raw(),
            size,
            size,
            image::ExtendedColorType::Rgba8,
        ).expect("encode png for ico");
        png_buffers.push((size, png_bytes));
    }

    let mut ico_data = Vec::new();
    ico_data.extend_from_slice(&[0, 0]);
    ico_data.extend_from_slice(&[1, 0]);
    ico_data.extend_from_slice(&(ico_sizes.len() as u16).to_le_bytes());

    let mut data_offset = 6 + 16 * ico_sizes.len() as u32;

    for (size, bytes) in &png_buffers {
        let w_byte = if *size == 256 { 0 } else { *size as u8 };
        let h_byte = if *size == 256 { 0 } else { *size as u8 };
        ico_data.push(w_byte);
        ico_data.push(h_byte);
        ico_data.push(0);
        ico_data.push(0);
        ico_data.extend_from_slice(&1u16.to_le_bytes());
        ico_data.extend_from_slice(&32u16.to_le_bytes());
        ico_data.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        ico_data.extend_from_slice(&data_offset.to_le_bytes());
        data_offset += bytes.len() as u32;
    }

    for (_, bytes) in &png_buffers {
        ico_data.extend_from_slice(bytes);
    }

    fs::write("assets/icon/icon.ico", &ico_data).expect("save assets/icon/icon.ico");
    fs::write("site/favicon.ico", &ico_data).expect("save site/favicon.ico");
    println!("Saved assets/icon/icon.ico and site/favicon.ico");

    // 3. Wordmark
    let mut wordmark = RgbaImage::new(320, 80);
    let icon_thumb = image::imageops::resize(&icon_512, 70, 70, image::imageops::FilterType::Lanczos3);
    image::imageops::overlay(&mut wordmark, &icon_thumb, 5, 5);
    wordmark.save("assets/icon/notmusic-wordmark.png").expect("save wordmark");

    // 4. Android (HP / Mobile) mipmaps & drawables
    let android_densities = [
        ("mdpi", 48),
        ("hdpi", 72),
        ("xhdpi", 96),
        ("xxhdpi", 144),
        ("xxxhdpi", 192),
    ];

    for (density, size) in &android_densities {
        let dir = format!("android/app/src/main/res/mipmap-{}", density);
        fs::create_dir_all(&dir).expect("create mipmap dir");

        let launcher = image::imageops::resize(&icon_512, *size, *size, image::imageops::FilterType::Lanczos3);
        launcher.save(format!("{}/ic_launcher.png", dir)).expect("save ic_launcher");

        let mut round = RgbaImage::new(*size, *size);
        let center = (*size as f64 - 1.0) / 2.0;
        let r_max = (*size as f64 / 2.0) - 1.0;

        for ry in 0..*size {
            for rx in 0..*size {
                let d = ((rx as f64 - center).hypot(ry as f64 - center)) / r_max;
                let src_p = launcher.get_pixel(rx, ry);
                if d <= 1.0 {
                    let edge = (1.0 - d) * r_max;
                    let a = (src_p[3] as f64 * edge.clamp(0.0, 1.0)) as u8;
                    round.put_pixel(rx, ry, Rgba([src_p[0], src_p[1], src_p[2], a]));
                } else {
                    round.put_pixel(rx, ry, Rgba([0, 0, 0, 0]));
                }
            }
        }
        round.save(format!("{}/ic_launcher_round.png", dir)).expect("save ic_launcher_round");
        println!("Generated Android mipmap-{}: ic_launcher.png & ic_launcher_round.png ({}x{})", density, size, size);
    }

    // Adaptive icon foreground: 432x432 transparent canvas with 288x288 centered icon
    fs::create_dir_all("android/app/src/main/res/drawable-xxxhdpi").expect("create drawable-xxxhdpi");
    let mut fg = RgbaImage::new(432, 432);
    let fg_icon = image::imageops::resize(&icon_512, 288, 288, image::imageops::FilterType::Lanczos3);
    image::imageops::overlay(&mut fg, &fg_icon, (432 - 288) / 2, (432 - 288) / 2);
    fg.save("android/app/src/main/res/drawable-xxxhdpi/ic_launcher_foreground.png").expect("save ic_launcher_foreground");
    println!("Saved android adaptive foreground ic_launcher_foreground.png");

    println!("All assets successfully regenerated from user SVG!");
}
