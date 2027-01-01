//! Minimal effect graph nodes for `CompositionEffectFactory`: the compositor only needs to be
//! told which Direct2D effect it is and what its properties are.
use windows::core::*;
use windows::Foundation::{IPropertyValue, PropertyValue};
use windows::Graphics::Effects::{IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectSource_Impl, IGraphicsEffect_Impl};
use windows::Win32::Foundation::E_INVALIDARG;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::System::WinRT::Graphics::Direct2D::*;

pub enum Value {
    F32(f32),
    U32(u32),
}

#[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
pub struct Effect {
    id: GUID,
    values: Vec<Value>,
    sources: Vec<IGraphicsEffectSource>,
    /// What the compositor calls it, and its first property, if that one is to be moved.
    name: &'static str,
    moves: &'static str,
}

impl Effect {
    pub fn saturation(source: IGraphicsEffectSource, amount: f32) -> IGraphicsEffect {
        Effect { id: CLSID_D2D1Saturation, values: vec![Value::F32(amount)], sources: vec![source], name: "", moves: "" }.into()
    }
    pub fn blur(source: IGraphicsEffectSource, sigma: f32) -> IGraphicsEffect {
        // Deviation, optimisation (balanced), border (hard: no transparent edge creeping in).
        Effect { id: CLSID_D2D1GaussianBlur, values: vec![Value::F32(sigma), Value::U32(1), Value::U32(1)], sources: vec![source], name: "", moves: "" }.into()
    }
    /// The first turns into the second as the weight falls from one to nothing; what is the same in both stays as it is.
    pub fn blend(a: IGraphicsEffectSource, b: IGraphicsEffectSource) -> IGraphicsEffect {
        Effect { id: CLSID_D2D1CrossFade, values: vec![Value::F32(1.0)], sources: vec![b, a], name: "Mix", moves: "Weight" }.into()
    }
    /// The first one, as far as the second lets it be seen.
    pub fn masked(a: IGraphicsEffectSource, mask: IGraphicsEffectSource) -> IGraphicsEffect {
        Effect { id: CLSID_D2D1AlphaMask, values: vec![], sources: vec![a, mask], name: "", moves: "" }.into()
    }
}

impl IGraphicsEffect_Impl for Effect_Impl {
    fn Name(&self) -> Result<HSTRING> {
        Ok(self.name.into())
    }
    fn SetName(&self, _: &HSTRING) -> Result<()> {
        Ok(())
    }
}
impl IGraphicsEffectSource_Impl for Effect_Impl {}
impl IGraphicsEffectD2D1Interop_Impl for Effect_Impl {
    fn GetEffectId(&self) -> Result<GUID> {
        Ok(self.id)
    }
    #[allow(clippy::not_unsafe_ptr_arg_deref)] // Windows calls it, with places of its own.
    fn GetNamedPropertyMapping(&self, name: &PCWSTR, index: *mut u32, how: *mut GRAPHICS_EFFECT_PROPERTY_MAPPING) -> Result<()> {
        unsafe {
            if self.moves.is_empty() || name.to_string().ok().as_deref() != Some(self.moves) || index.is_null() || how.is_null() {
                return Err(E_INVALIDARG.into());
            }
            (*index, *how) = (0, GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT);
        }
        Ok(())
    }
    fn GetPropertyCount(&self) -> Result<u32> {
        Ok(self.values.len() as u32)
    }
    fn GetProperty(&self, i: u32) -> Result<IPropertyValue> {
        match self.values.get(i as usize) {
            Some(Value::F32(v)) => PropertyValue::CreateSingle(*v)?.cast(),
            Some(Value::U32(v)) => PropertyValue::CreateUInt32(*v)?.cast(),
            None => Err(E_INVALIDARG.into()),
        }
    }
    fn GetSource(&self, i: u32) -> Result<IGraphicsEffectSource> {
        self.sources.get(i as usize).cloned().ok_or_else(|| E_INVALIDARG.into())
    }
    fn GetSourceCount(&self) -> Result<u32> {
        Ok(self.sources.len() as u32)
    }
}
