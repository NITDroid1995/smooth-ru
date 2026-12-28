//! A film or a song, played by Windows. The picture goes straight to the compositor, so nothing is copied and nothing is painted.
use crate::Gfx;
use smooth_shapes::Rect;
use windows::core::*;
use windows::Foundation::{Size, TimeSpan, Uri};
use windows::Media::Core::MediaSource;
use windows::Media::Playback::*;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

pub struct Film {
    player: MediaPlayer,
    pub visual: SpriteVisual,
    pub path: String,
}
impl Film {
    pub fn new(gfx: &Gfx, path: &str) -> Result<Film> {
        let player = MediaPlayer::new()?;
        // Or our own pill would show it as the music that is playing.
        player.CommandManager()?.SetIsEnabled(false)?;
        player.SetSource(&MediaSource::CreateFromUri(&Uri::CreateUri(&HSTRING::from(address(path)))?)?)?;
        let c = &gfx.compositor;
        let surface = player.GetSurface(c)?;
        let brush = c.CreateSurfaceBrushWithSurface(&surface.CompositionSurface()?)?;
        brush.SetStretch(CompositionStretch::Uniform)?;
        let visual = c.CreateSpriteVisual()?;
        visual.SetBrush(&brush)?;
        player.Play()?;
        Ok(Film { player, visual, path: path.into() })
    }
    /// Where the picture goes, in pixels, with round corners.
    pub fn place(&self, r: Rect, radius: f32) -> Result<()> {
        let size = Vector2 { X: r.w, Y: r.h };
        self.visual.SetOffset(Vector3 { X: r.x, Y: r.y, Z: 0.0 })?;
        self.visual.SetSize(size)?;
        self.player.SetSurfaceSize(Size { Width: r.w, Height: r.h })?;
        let c = self.visual.Compositor()?;
        let g = c.CreateRoundedRectangleGeometry()?;
        g.SetSize(size)?;
        g.SetCornerRadius(Vector2 { X: radius, Y: radius })?;
        self.visual.SetClip(&c.CreateGeometricClipWithGeometry(&g)?)
    }
    fn session(&self) -> Result<MediaPlaybackSession> {
        self.player.PlaybackSession()
    }
    /// Seconds: where it is, and how long it is.
    pub fn time(&self) -> (f64, f64) {
        let s = |t: Result<TimeSpan>| t.map_or(0.0, |t| t.Duration as f64 / 1e7);
        self.session().map_or((0.0, 0.0), |p| (s(p.Position()), s(p.NaturalDuration())))
    }
    pub fn plays(&self) -> bool {
        self.session().and_then(|s| s.PlaybackState()).is_ok_and(|s| matches!(s, MediaPlaybackState::Playing | MediaPlaybackState::Opening | MediaPlaybackState::Buffering))
    }
    pub fn toggle(&self) {
        let (at, all) = self.time();
        if self.plays() && !(all > 0.0 && at >= all) {
            let _ = self.player.Pause();
        } else {
            if all > 0.0 && at >= all - 0.1 {
                self.seek(0.0);
            }
            let _ = self.player.Play();
        }
    }
    pub fn seek(&self, to: f64) {
        let _ = self.session().and_then(|s| s.SetPosition(TimeSpan { Duration: (to.max(0.0) * 1e7) as i64 }));
    }
}
impl Drop for Film {
    fn drop(&mut self) {
        // It would go on playing until somebody collects it.
        let _ = self.player.Pause();
        let _ = self.player.Close();
    }
}
/// `C:\a b\ü.mp4` → `file:///C:/a%20b/%C3%BC.mp4`.
fn address(path: &str) -> String {
    let mut s = String::from(if path.starts_with(r"\\") { "file:" } else { "file:///" });
    for b in path.replace('\\', "/").bytes() {
        if b.is_ascii_alphanumeric() || b"/:.-_~".contains(&b) {
            s.push(b as char);
        } else {
            s.push_str(&format!("%{b:02X}"));
        }
    }
    s
}
#[cfg(test)]
mod tests {
    #[test]
    fn the_address_of_a_file() {
        assert_eq!(super::address(r"C:\a b\ü#1.mp4"), "file:///C:/a%20b/%C3%BC%231.mp4");
        assert_eq!(super::address(r"\\nas\films\x.mkv"), "file://nas/films/x.mkv");
    }
}
