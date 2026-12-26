pub trait Resource {}

#[derive(Debug, Clone)]
pub struct ResourceCell<T> {
    value: std::rc::Rc<std::cell::RefCell<T>>,
}

impl<T> ResourceCell<T> {
    pub fn borrow(&self) -> Result<std::cell::Ref<'_, T>, ResourceError> {
        self.value.try_borrow().map_err(|_| ResourceError::Busy)
    }

    pub fn borrow_mut(&self) -> Result<std::cell::RefMut<'_, T>, ResourceError> {
        self.value.try_borrow_mut().map_err(|_| ResourceError::Busy)
    }
}

#[derive(Debug, Clone, Default)]
pub struct ResourceStorage {
    resources: ahash::AHashMap<std::any::TypeId, std::rc::Rc<dyn std::any::Any>>,
}

impl ResourceStorage {
    pub fn new() -> Self {
        Default::default()
    }

    pub fn insert<T>(&mut self, resource: T) -> Result<(), ResourceError> where T: Resource + 'static {
        let typed = std::rc::Rc::new(std::cell::RefCell::new(resource));
        let wrap = typed as std::rc::Rc<dyn std::any::Any>;

        let typ = std::any::TypeId::of::<T>();
        self.resources.insert(typ, wrap);

        Ok(())
    }

    pub fn remove<T>(&mut self) -> Result<T, ResourceError> where T: Resource + 'static {
        let typ = std::any::TypeId::of::<T>();
        let std::collections::hash_map::Entry::Occupied(entry) = self.resources.entry(typ) else {
            return Err(ResourceError::NotFound);
        };
        if std::rc::Rc::strong_count(entry.get()) != 1 {
            return Err(ResourceError::Busy);
        }

        let typed = entry.remove().downcast::<std::cell::RefCell<T>>().unwrap();
        Ok(std::rc::Rc::into_inner(typed).unwrap().into_inner())
    }

    pub fn find<T>(&self) -> Result<ResourceCell<T>, ResourceError> where T: Resource + 'static {
        let typ = std::any::TypeId::of::<T>();
        let wrap_ref = self.resources.get(&typ).ok_or(ResourceError::NotFound)?;
        let wrap = wrap_ref.clone();

        let typed = wrap.downcast::<std::cell::RefCell<T>>().unwrap();
        Ok(ResourceCell { value: typed })
    }
}

// error handling

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResourceError {
    AlreadyExist,
    NotFound,
    Busy,
}

impl std::fmt::Display for ResourceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::AlreadyExist => write!(f, "already exist error"),
            Self::NotFound => write!(f, "not found error"),
            Self::Busy => write!(f, "busy error"),
        }
    }
}

impl std::error::Error for ResourceError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn busy_removal_keeps_the_original_resource() {
        #[derive(Debug, PartialEq)]
        struct Counter(u32);
        impl Resource for Counter {}

        let mut storage = ResourceStorage::new();
        storage.insert(Counter(1)).unwrap();
        let handle = storage.find::<Counter>().unwrap();
        assert_eq!(storage.remove::<Counter>(), Err(ResourceError::Busy));
        handle.borrow_mut().unwrap().0 += 1;
        assert_eq!(storage.find::<Counter>().unwrap().borrow().unwrap().0, 2);
        drop(handle);
        assert_eq!(storage.remove::<Counter>(), Ok(Counter(2)));
        assert_eq!(storage.remove::<Counter>(), Err(ResourceError::NotFound));
    }
}
