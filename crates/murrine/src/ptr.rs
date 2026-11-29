use std::fmt;
use std::marker::PhantomData;

/// A GPU address holding a `T`.
#[repr(transparent)]
pub struct GpuPtr<T: ?Sized> {
    address: u64,
    target: PhantomData<*const T>,
}

impl<T: ?Sized> GpuPtr<T> {
    #[cfg(any(test, target_os = "linux"))]
    pub(crate) fn new(address: u64) -> Self {
        Self { address, target: PhantomData }
    }

    pub fn address(self) -> u64 {
        self.address
    }
}

impl<T: ?Sized> Clone for GpuPtr<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T: ?Sized> Copy for GpuPtr<T> {}

impl<T: ?Sized> fmt::Debug for GpuPtr<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:#x}", self.address)
    }
}
