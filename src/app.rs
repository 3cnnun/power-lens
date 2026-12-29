use std::ptr::NonNull;
use std::sync::Arc;

use naui_winui3::Microsoft::UI::Xaml::Controls::XamlControlsResources;
use naui_winui3::Microsoft::UI::Xaml::Markup::{
    IXamlMetadataProvider, IXamlMetadataProvider_Impl, IXamlMetadataProvider_Vtbl, IXamlType,
    XmlnsDefinition,
};
use naui_winui3::Microsoft::UI::Xaml::XamlTypeInfo::XamlControlsXamlMetaDataProvider;
use naui_winui3::Microsoft::UI::Xaml::{
    Application, IApplicationFactory, IApplicationOverrides, IApplicationOverrides_Impl,
    IApplicationOverrides_Vtbl, LaunchActivatedEventArgs, ResourceDictionary,
};
use naui_winui3::{ChildClass, Compose, CreateInstanceFn};
use windows_core::{
    Array, ComObject, ComObjectInner, ComObjectInterface, IInspectable, IInspectable_Vtbl,
    IUnknown, IUnknownImpl, Interface, InterfaceRef, Ref, GUID, HRESULT,
};

use crate::sampler::PowerSampler;
use crate::tray::SingleInstance;
use crate::source::ChargerSource;

pub struct PowerApp {
    provider: XamlControlsXamlMetaDataProvider,
    instance: Arc<SingleInstance>,
    sampler: Arc<PowerSampler>,
    source: Arc<ChargerSource>,
}

impl IApplicationOverrides_Impl for PowerAppImpl {
    fn OnLaunched(&self, _args: Ref<'_, LaunchActivatedEventArgs>) -> windows_core::Result<()> {
        let current = Application::Current()?;
        if let Ok(fluent) = XamlControlsResources::new().and_then(|r| r.cast::<ResourceDictionary>()) {
            if let Ok(merged) = current.Resources().and_then(|r| r.MergedDictionaries()) {
                let _ = merged.Append(&fluent);
            }
        }
        if let Err(error) = crate::run_window(
            Arc::clone(&self.this.instance),
            Arc::clone(&self.this.sampler),
            Arc::clone(&self.this.source),
        ) {
            crate::debug_log(&format!("run_window failed: {error:?}"));
        }
        Ok(())
    }
}

impl IXamlMetadataProvider_Impl for PowerAppImpl {
    fn GetXamlType(
        &self,
        r#type: &naui_winui3::Windows::UI::Xaml::Interop::TypeName,
    ) -> windows_core::Result<IXamlType> {
        self.this.provider.GetXamlType(r#type)
    }

    fn GetXamlTypeByFullName(&self, full_name: &windows_core::HSTRING) -> windows_core::Result<IXamlType> {
        self.this.provider.GetXamlTypeByFullName(full_name)
    }

    fn GetXmlnsDefinitions(&self) -> windows_core::Result<Array<XmlnsDefinition>> {
        self.this.provider.GetXmlnsDefinitions()
    }
}

#[repr(C)]
pub struct PowerAppImpl {
    identity: &'static IInspectable_Vtbl,
    overrides: &'static IApplicationOverrides_Vtbl,
    metadata: &'static IXamlMetadataProvider_Vtbl,
    this: PowerApp,
    count: windows_core::imp::WeakRefCount,
}

impl PowerAppImpl {
    const VTABLE_IDENTITY: IInspectable_Vtbl = IInspectable_Vtbl::new::<Self, Application, 0>();
    const VTABLE_OVERRIDES: IApplicationOverrides_Vtbl = IApplicationOverrides_Vtbl::new::<Self, -1>();
    const VTABLE_METADATA: IXamlMetadataProvider_Vtbl = IXamlMetadataProvider_Vtbl::new::<Self, -2>();

    fn into_outer(this: PowerApp) -> Self {
        Self {
            identity: &Self::VTABLE_IDENTITY,
            overrides: &Self::VTABLE_OVERRIDES,
            metadata: &Self::VTABLE_METADATA,
            this,
            count: windows_core::imp::WeakRefCount::new(),
        }
    }
}

impl IUnknownImpl for PowerAppImpl {
    type Impl = PowerApp;

    fn get_impl(&self) -> &Self::Impl { &self.this }
    fn get_impl_mut(&mut self) -> &mut Self::Impl { &mut self.this }
    fn into_inner(self) -> Self::Impl { self.this }
    fn AddRef(&self) -> u32 { self.count.add_ref() }

    unsafe fn Release(self_: *mut Self) -> u32 {
        let remaining = (*self_).count.release();
        if remaining == 0 {
            drop(Box::from_raw(self_));
        }
        remaining
    }

    fn is_reference_count_one(&self) -> bool { self.count.is_one() }

    fn to_object(&self) -> ComObject<Self::Impl> {
        self.count.add_ref();
        unsafe { ComObject::from_raw(NonNull::from(self)) }
    }

    unsafe fn GetTrustLevel(&self, value: *mut i32) -> HRESULT {
        if value.is_null() { return HRESULT(-2147467261); }
        *value = 0;
        HRESULT(0)
    }

    unsafe fn QueryInterface(&self, iid: *const GUID, interface: *mut *mut std::ffi::c_void) -> HRESULT {
        if iid.is_null() || interface.is_null() { return HRESULT(-2147467261); }
        let iid = *iid;
        let ptr = if iid == <IInspectable as Interface>::IID || iid == <IUnknown as Interface>::IID {
            &self.identity as *const _ as *const std::ffi::c_void
        } else if IApplicationOverrides_Vtbl::matches(&iid) {
            &self.overrides as *const _ as *const std::ffi::c_void
        } else if IXamlMetadataProvider_Vtbl::matches(&iid) {
            &self.metadata as *const _ as *const std::ffi::c_void
        } else if iid == <windows_core::imp::IMarshal as Interface>::IID {
            return windows_core::imp::marshaler(self.to_interface::<IInspectable>().into(), interface);
        } else {
            std::ptr::null()
        };
        *interface = ptr as *mut std::ffi::c_void;
        if ptr.is_null() { HRESULT(-2147467262) } else { self.count.add_ref(); HRESULT(0) }
    }
}

impl ComObjectInterface<IInspectable> for PowerAppImpl {
    fn as_interface_ref(&self) -> InterfaceRef<'_, IInspectable> {
        unsafe { std::mem::transmute(&self.identity) }
    }
}

impl ComObjectInterface<IUnknown> for PowerAppImpl {
    fn as_interface_ref(&self) -> InterfaceRef<'_, IUnknown> {
        unsafe { std::mem::transmute(&self.identity) }
    }
}

impl ComObjectInterface<IApplicationOverrides> for PowerAppImpl {
    fn as_interface_ref(&self) -> InterfaceRef<'_, IApplicationOverrides> {
        unsafe { std::mem::transmute(&self.overrides) }
    }
}

impl ComObjectInterface<IXamlMetadataProvider> for PowerAppImpl {
    fn as_interface_ref(&self) -> InterfaceRef<'_, IXamlMetadataProvider> {
        unsafe { std::mem::transmute(&self.metadata) }
    }
}

impl ComObjectInner for PowerApp {
    type Outer = PowerAppImpl;

    fn into_object(self) -> ComObject<Self> {
        let boxed = Box::new(PowerAppImpl::into_outer(self));
        unsafe { ComObject::from_raw(NonNull::new_unchecked(Box::into_raw(boxed))) }
    }
}

impl From<PowerApp> for IInspectable {
    fn from(app: PowerApp) -> Self {
        ComObject::new(app).into_interface()
    }
}

impl ChildClass for PowerApp {
    type BaseType = Application;
    type FactoryInterface = IApplicationFactory;

    fn create_interface_fn(vtable: &<Self::FactoryInterface as Interface>::Vtable) -> CreateInstanceFn {
        vtable.CreateInstance
    }

    fn identity_vtable(vtable: &mut Self::Outer) -> &mut &'static IInspectable_Vtbl {
        &mut vtable.identity
    }

    fn ref_count(vtable: &Self::Outer) -> &windows_core::imp::WeakRefCount {
        &vtable.count
    }

    fn into_outer(self) -> Self::Outer {
        PowerAppImpl::into_outer(self)
    }
}

pub fn compose(
    instance: Arc<SingleInstance>,
    sampler: Arc<PowerSampler>,
    source: Arc<ChargerSource>,
) -> windows_core::Result<Application> {
    XamlControlsXamlMetaDataProvider::Initialize()?;
    let provider = XamlControlsXamlMetaDataProvider::new()?;
    Compose::compose(PowerApp { provider, instance, sampler, source })
}
