//! A picture that falls to dust: every few pixels of it are a grain of their own, and the wind takes them one by one.
use crate::thumbs::Tree;
use smooth_shapes::Rect;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;

/// What the graphics card needs to do it. Takes a moment to make, so it is made before it is needed.
pub struct Wind {
    dev: ID3D11Device,
    ctx: ID3D11DeviceContext,
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    blend: ID3D11BlendState,
    raster: ID3D11RasterizerState,
}
/// A picture on the graphics card, waiting.
pub struct Photo {
    view: ID3D11ShaderResourceView,
    size: (u32, u32),
}
pub struct Dust {
    // Before the tree that shows it.
    chain: IDXGISwapChain1,
    target: ID3D11RenderTargetView,
    consts: ID3D11Buffer,
    photo: Photo,
    fixed: Fixed,
    count: u32,
    _tree: Tree,
}

/// As the shader reads it.
#[repr(C)]
#[derive(Clone, Copy)]
struct Fixed {
    stage: [f32; 2],
    corner: [f32; 2],
    size: [f32; 2],
    cell: f32,
    columns: u32,
    t: f32,
    scale: f32,
    _pad: [f32; 2],
}

const SHADER: &str = r"
cbuffer Fixed : register(b0) { float2 stage; float2 corner; float2 size; float cell; uint columns; float t; float scale; float2 pad; };
Texture2D<float4> photo : register(t0);
struct Grain { float4 at : SV_Position; float2 px : TEXCOORD0; nointerpolation float a : TEXCOORD1; };

float chance(float2 p) {
    float3 q = frac(p.xyx * float3(0.1031, 0.1030, 0.0973));
    q += dot(q, q.yzx + 33.33);
    return frac((q.x + q.y) * q.z);
}
float clouds(float2 p) {
    float2 i = floor(p), f = frac(p);
    f = f * f * (3.0 - 2.0 * f);
    return lerp(lerp(chance(i), chance(i + float2(1, 0)), f.x), lerp(chance(i + float2(0, 1)), chance(i + float2(1, 1)), f.x), f.y);
}
Grain vs(uint v : SV_VertexID, uint n : SV_InstanceID) {
    float2 id = float2(n % columns, n / columns);
    float2 from = id * cell, to = min(from + cell, size);
    float2 uv = from / size;
    float a = chance(id), b = chance(id + 71.7), c = chance(id + 163.1);
    // The edge that is eaten away goes from the left to the right, and is not straight.
    float start = 0.08 + 0.46 * (0.8 * uv.x + 0.2 * (1.0 - uv.y)) + 0.13 * clouds(from / (90.0 * scale)) + 0.05 * a;
    float p = saturate((t - start) / 0.28);
    float2 fly = float2(70.0 + 190.0 * b, -(30.0 + 150.0 * c)) * p * p;
    float turn = 6.28 * clouds(from / (60.0 * scale) + t * 2.0);
    fly += float2(cos(turn), sin(turn)) * 34.0 * p * p;
    float2 mid = (from + to) * 0.5, k = float2(v & 1, v >> 1), px = lerp(from, to, k);
    float2 q = corner + mid + (px - mid) * (1.0 - 0.7 * p) + fly * scale;
    Grain o;
    o.at = float4(q / stage * float2(2, -2) + float2(-1, 1), 0, 1);
    // One that is gone is not drawn at all.
    if (p >= 1.0) o.at = float4(2, 2, 2, 1);
    o.px = px;
    o.a = 1.0 - p * p;
    return o;
}
float4 ps(Grain g) : SV_Target { return float4(photo.Load(int3(g.px, 0)).rgb * g.a, g.a); }
";

unsafe fn compile(entry: PCSTR, target: PCSTR) -> Result<ID3DBlob> {
    let mut code = None;
    unsafe { D3DCompile(SHADER.as_ptr() as _, SHADER.len(), None, None, None, entry, target, 0, 0, &mut code, None)? };
    code.ok_or_else(Error::empty)
}
unsafe fn bytes(b: &ID3DBlob) -> &[u8] {
    unsafe { std::slice::from_raw_parts(b.GetBufferPointer() as *const u8, b.GetBufferSize()) }
}

impl Wind {
    pub fn new() -> Option<Wind> {
        (|| -> Result<Wind> {
            unsafe {
                let (mut dev, mut ctx) = (None, None);
                let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_SINGLETHREADED;
                D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, HMODULE::default(), flags, None, D3D11_SDK_VERSION, Some(&mut dev), None, Some(&mut ctx))?;
                let (dev, ctx) = (dev.ok_or_else(Error::empty)?, ctx.ok_or_else(Error::empty)?);
                let (v, p) = (compile(s!("vs"), s!("vs_4_0"))?, compile(s!("ps"), s!("ps_4_0"))?);
                let (mut vs, mut ps, mut blend, mut raster) = (None, None, None, None);
                dev.CreateVertexShader(bytes(&v), None, Some(&mut vs))?;
                dev.CreatePixelShader(bytes(&p), None, Some(&mut ps))?;
                let mut d = D3D11_BLEND_DESC::default();
                d.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
                    BlendEnable: true.into(),
                    SrcBlend: D3D11_BLEND_ONE,
                    DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
                    BlendOp: D3D11_BLEND_OP_ADD,
                    SrcBlendAlpha: D3D11_BLEND_ONE,
                    DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
                    BlendOpAlpha: D3D11_BLEND_OP_ADD,
                    RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
                };
                dev.CreateBlendState(&d, Some(&mut blend))?;
                dev.CreateRasterizerState(&D3D11_RASTERIZER_DESC { FillMode: D3D11_FILL_SOLID, CullMode: D3D11_CULL_NONE, ..Default::default() }, Some(&mut raster))?;
                let all = (vs.ok_or_else(Error::empty)?, ps.ok_or_else(Error::empty)?, blend.ok_or_else(Error::empty)?, raster.ok_or_else(Error::empty)?);
                Ok(Wind { dev, ctx, vs: all.0, ps: all.1, blend: all.2, raster: all.3 })
            }
        })()
        .ok()
    }
    /// The graphics card is still there.
    pub fn valid(&self) -> bool {
        unsafe { self.dev.GetDeviceRemovedReason().is_ok() }
    }
    /// `pixels`: blue, green, red and a byte that does not matter, from the top left.
    pub fn photo(&self, pixels: &[u8], w: u32, h: u32) -> Option<Photo> {
        if w == 0 || h == 0 || pixels.len() != w as usize * h as usize * 4 {
            return None;
        }
        (|| -> Result<Photo> {
            unsafe {
                let d = D3D11_TEXTURE2D_DESC {
                    Width: w,
                    Height: h,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_B8G8R8X8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Usage: D3D11_USAGE_IMMUTABLE,
                    BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                    ..Default::default()
                };
                let data = D3D11_SUBRESOURCE_DATA { pSysMem: pixels.as_ptr() as _, SysMemPitch: w * 4, SysMemSlicePitch: 0 };
                let (mut tex, mut view) = (None, None);
                self.dev.CreateTexture2D(&d, Some(&data), Some(&mut tex))?;
                self.dev.CreateShaderResourceView(&tex.ok_or_else(Error::empty)?, None, Some(&mut view))?;
                Ok(Photo { view: view.ok_or_else(Error::empty)?, size: (w, h) })
            }
        })()
        .ok()
    }
}

/// Grains are a few pixels large; for a large picture larger, so that there are never too many.
fn grain(w: u32, h: u32, scale: f32) -> u32 {
    ((w as f32 * h as f32 / 45_000.0).sqrt().ceil()).max((4.0 * scale).round()) as u32
}

impl Dust {
    /// `win` is a window of ours, `stage` is its size, and the picture begins at `corner` of it.
    pub fn new(wind: &Wind, photo: Photo, win: isize, stage: (u32, u32), corner: (f32, f32), scale: f32) -> Option<Dust> {
        (|| -> Result<Dust> {
            unsafe {
                let tree = Tree::new(HWND(win as _)).ok_or_else(Error::empty)?;
                let factory: IDXGIFactory2 = wind.dev.cast::<IDXGIDevice>()?.GetAdapter()?.GetParent()?;
                let d = DXGI_SWAP_CHAIN_DESC1 {
                    Width: stage.0,
                    Height: stage.1,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                    BufferCount: 2,
                    SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                    AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                    ..Default::default()
                };
                let chain = factory.CreateSwapChainForComposition(&wind.dev, &d, None)?;
                let (mut target, mut consts) = (None, None);
                wind.dev.CreateRenderTargetView(&chain.GetBuffer::<ID3D11Texture2D>(0)?, None, Some(&mut target))?;
                let d = D3D11_BUFFER_DESC { ByteWidth: size_of::<Fixed>() as u32, Usage: D3D11_USAGE_DEFAULT, BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32, ..Default::default() };
                wind.dev.CreateBuffer(&d, None, Some(&mut consts))?;
                let (w, h) = photo.size;
                let cell = grain(w, h, scale);
                let columns = w.div_ceil(cell);
                let fixed = Fixed { stage: [stage.0 as f32, stage.1 as f32], corner: [corner.0, corner.1], size: [w as f32, h as f32], cell: cell as f32, columns, t: 0.0, scale, _pad: [0.0; 2] };
                let (target, consts) = (target.ok_or_else(Error::empty)?, consts.ok_or_else(Error::empty)?);
                let mut s = Dust { chain, target, consts, photo, fixed, count: columns * h.div_ceil(cell), _tree: tree };
                s.at(wind, 0.0)?;
                s._tree.host.SetContent(&s.chain)?;
                s._tree.dev.Commit()?;
                Ok(s)
            }
        })()
        .ok()
    }
    /// 0 is the whole picture, at 1 nothing is left.
    pub fn at(&mut self, wind: &Wind, t: f32) -> Result<()> {
        self.fixed.t = t;
        let c = &wind.ctx;
        unsafe {
            c.UpdateSubresource(&self.consts, 0, None, &self.fixed as *const _ as _, 0, 0);
            c.ClearRenderTargetView(&self.target, &[0.0; 4]);
            c.OMSetRenderTargets(Some(&[Some(self.target.clone())]), None);
            c.OMSetBlendState(&wind.blend, None, u32::MAX);
            c.RSSetState(&wind.raster);
            c.RSSetViewports(Some(&[D3D11_VIEWPORT { Width: self.fixed.stage[0], Height: self.fixed.stage[1], MaxDepth: 1.0, ..Default::default() }]));
            c.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            c.VSSetShader(&wind.vs, None);
            c.PSSetShader(&wind.ps, None);
            c.VSSetConstantBuffers(0, Some(&[Some(self.consts.clone())]));
            c.PSSetShaderResources(0, Some(&[Some(self.photo.view.clone())]));
            c.DrawInstanced(4, self.count, 0, 0);
            self.chain.Present(0, DXGI_PRESENT(0)).ok()
        }
    }
}

/// How far grains may fly beyond the picture, as the room around it, on a screen of that scale.
pub fn room(r: Rect, scale: f32) -> Rect {
    let k = 300.0 * scale;
    smooth_shapes::rect(r.x - k, r.y - k, r.w + 2.0 * k, r.h + 2.0 * k)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn never_too_many_grains() {
        assert_eq!(grain(400, 300, 1.0), 4);
        assert_eq!(grain(400, 300, 2.0), 8);
        for (w, h) in [(2560, 1440), (3840, 2160), (7680, 4320)] {
            let g = grain(w, h, 1.0);
            assert!(w.div_ceil(g) * h.div_ceil(g) < 46_000);
        }
    }
    #[test]
    fn the_card_understands_the_shader() {
        unsafe {
            compile(s!("vs"), s!("vs_4_0")).unwrap();
            compile(s!("ps"), s!("ps_4_0")).unwrap();
        }
        assert_eq!(size_of::<Fixed>() % 16, 0);
    }
    /// `cargo test --release -p smooth-compose costs -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn what_it_costs() {
        use windows::Win32::UI::WindowsAndMessaging::*;
        unsafe {
            let t = std::time::Instant::now();
            let wind = Wind::new().unwrap();
            println!("ready in {:?}", t.elapsed());
            let (w, h) = (2560u32, 1440u32);
            let win = CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP, w!("STATIC"), w!(""), WS_POPUP, 0, 0, w as i32, h as i32, None, None, None, None).unwrap();
            let t = std::time::Instant::now();
            let photo = wind.photo(&vec![90; (w * h * 4) as usize], w, h).unwrap();
            let mut dust = Dust::new(&wind, photo, win.0 as _, (w, h), (0.0, 0.0), 1.0).unwrap();
            println!("photograph and stage {:?}, {} grains", t.elapsed(), dust.count);
            let query = |kind| {
                let mut q = None;
                wind.dev.CreateQuery(&D3D11_QUERY_DESC { Query: kind, MiscFlags: 0 }, Some(&mut q)).unwrap();
                q.unwrap()
            };
            let (span, a, b) = (query(D3D11_QUERY_TIMESTAMP_DISJOINT), query(D3D11_QUERY_TIMESTAMP), query(D3D11_QUERY_TIMESTAMP));
            for t in [0.0, 0.3, 0.5, 0.7] {
                wind.ctx.Begin(&span);
                wind.ctx.End(&a);
                let cpu = std::time::Instant::now();
                dust.at(&wind, t).unwrap();
                let cpu = cpu.elapsed();
                wind.ctx.End(&b);
                wind.ctx.End(&span);
                let (mut d, mut from, mut to) = (D3D11_QUERY_DATA_TIMESTAMP_DISJOINT::default(), 0u64, 0u64);
                while wind.ctx.GetData(&span, Some(&mut d as *mut _ as _), size_of_val(&d) as u32, 0).is_err() || d.Frequency == 0 {}
                while wind.ctx.GetData(&a, Some(&mut from as *mut _ as _), 8, 0).is_err() || from == 0 {}
                while wind.ctx.GetData(&b, Some(&mut to as *mut _ as _), 8, 0).is_err() || to == 0 {}
                println!("at {t}: card {:.3} ms, processor {:.3} ms", (to - from) as f64 / d.Frequency as f64 * 1e3, cpu.as_secs_f64() * 1e3);
            }
            drop(dust);
            let _ = DestroyWindow(win);
        }
    }
}
