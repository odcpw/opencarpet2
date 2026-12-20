//! A screenshot is taken only on request, from the finished SDL frame.
use super::FrameBuf;
use std::io::{self, Write};
use std::path::Path;

pub(super) struct Screenshot {
    width: usize,
    height: usize,
    rgba: Vec<u8>,
}

impl Screenshot {
    pub(super) fn capture(frame: &FrameBuf) -> Self {
        // SDL displays opaque RGB even where a blended HUD left alpha behind.
        let rgba = frame
            .pixels
            .iter()
            .flat_map(|pixel| (pixel | 0xff00_0000).to_le_bytes())
            .collect();
        Self {
            width: frame.width,
            height: frame.height,
            rgba,
        }
    }

    pub(super) fn preview(&self, panel: &mut FrameBuf) {
        let w = 416.min(self.width * 196 / self.height).max(1);
        let h = 196.min(self.height * w / self.width).max(1);
        let left = (panel.width - w) / 2;
        let top = 32 + (196 - h) / 2;
        for y in 0..h {
            let src = y * self.height / h * self.width;
            let dest = (top + y) * panel.width + left;
            for x in 0..w {
                let offset = (src + x * self.width / w) * 4;
                panel.pixels[dest + x] =
                    u32::from_le_bytes(self.rgba[offset..offset + 4].try_into().unwrap());
            }
        }
    }

    fn png(&self) -> io::Result<Vec<u8>> {
        let mut result = Vec::new();
        let mut encoder = png::Encoder::new(&mut result, self.width as u32, self.height as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header()?;
        writer.write_image_data(&self.rgba)?;
        writer.finish()?;
        Ok(result)
    }

    pub(super) fn save(&self, dir: &Path) -> io::Result<String> {
        use std::time::{SystemTime, UNIX_EPOCH};
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        let name = format!("game-{stamp}.png");
        let data = self.png()?;
        std::fs::create_dir_all(dir)?;
        std::fs::File::create_new(dir.join(&name))?.write_all(&data)?;
        Ok(name)
    }
}

// X11 and Wayland may request the data only when the player pastes.
// Keep the clipboard owner alive after dismissing the review.
#[derive(Default)]
pub(super) struct Clipboard {
    #[cfg(any(target_os = "linux", windows))]
    owner: Option<arboard::Clipboard>,
}

impl Clipboard {
    #[cfg(any(target_os = "linux", windows))]
    pub(super) fn copy(&mut self, shot: &Screenshot) -> io::Result<()> {
        if self.owner.is_none() {
            self.owner = Some(arboard::Clipboard::new().map_err(io::Error::other)?);
        }
        self.owner
            .as_mut()
            .unwrap()
            .set_image(arboard::ImageData {
                width: shot.width,
                height: shot.height,
                bytes: (&shot.rgba[..]).into(),
            })
            .map_err(io::Error::other)
    }

    #[cfg(target_os = "macos")]
    pub(super) fn copy(&mut self, shot: &Screenshot) -> io::Result<()> {
        use std::process::{Command, Stdio};
        // Feed PNG bytes directly to AppKit without a temporary file, shell,
        // or permission to capture the desktop. Verify the pasteboard write.
        const WRITE: &str = r#"
            ObjC.import('AppKit')
            const png = $.NSFileHandle.fileHandleWithStandardInput.readDataToEndOfFile
            const board = $.NSPasteboard.generalPasteboard
            const type = $('public.png')
            if (!png.length) throw Error('Missing screenshot')
            board.clearContents
            if (!board.setDataForType(png, type) || !board.dataForType(type).isEqualToData(png))
                throw Error('Could not write screenshot')
        "#;
        let png = shot.png()?;
        let mut child = Command::new("/usr/bin/osascript")
            .args(["-l", "JavaScript", "-e", WRITE])
            .stdin(Stdio::piped())
            .spawn()?;
        let written = child.stdin.take().unwrap().write_all(&png);
        let status = child.wait()?;
        written?;
        if status.success() {
            Ok(())
        } else {
            Err(io::Error::other("Pasteboard unavailable"))
        }
    }

    #[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
    pub(super) fn copy(&mut self, _: &Screenshot) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

// Run only on disposable release runners. Never touch a developer's clipboard
// as a side effect of the normal SDL smoke test or the unit tests.
pub(crate) fn smoke_clipboard() {
    let mut frame = FrameBuf::new(2, 2);
    frame
        .pixels
        .copy_from_slice(&[0xff0000ff, 0xff00ff00, 0xffff0000, 0xff111111]);
    let shot = Screenshot::capture(&frame);
    let mut clipboard = Clipboard::default();
    clipboard.copy(&shot).expect("Copy test image");
    #[cfg(any(target_os = "linux", windows))]
    {
        let actual = clipboard
            .owner
            .as_mut()
            .unwrap()
            .get_image()
            .expect("Read test image");
        assert_eq!((actual.width, actual.height), (2, 2));
        assert_eq!(&*actual.bytes, &shot.rgba);
    }
    println!("SMOKE CLIPBOARD OK");
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preview_and_png_preserve_the_first_opaque_frame() {
        let mut frame = FrameBuf::new(2, 1);
        frame.pixels.copy_from_slice(&[0x00030201, 0x60060504]);
        let shot = Screenshot::capture(&frame);
        frame.clear(0);
        let mut panel = FrameBuf::new(640, 320);
        shot.preview(&mut panel);
        assert_eq!(panel.pixels[100 * 640 + 200], 0xff030201);
        assert_eq!(panel.pixels[100 * 640 + 400], 0xff060504);
        let mut reader = png::Decoder::new(io::Cursor::new(shot.png().unwrap()))
            .read_info()
            .unwrap();
        let mut rgba = [0; 8];
        reader.next_frame(&mut rgba).unwrap();
        assert_eq!(rgba, [1, 2, 3, 255, 4, 5, 6, 255]);
    }
}
