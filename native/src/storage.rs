//! Adapted from Leafish src/world/storage.rs. The game supplies its own
//! compact material type, so the native target needs no legacy block tables.
#[derive(Clone)]
pub struct BlockStorage<B> {
    blocks: Vec<B>,
}

impl<B: Copy + Eq> BlockStorage<B> {
    pub fn new_default(size: usize, def: B) -> Self {
        Self {
            blocks: vec![def; size],
        }
    }

    pub fn get(&self, idx: usize) -> B {
        self.blocks[idx]
    }

    /// Returns whether the caller should invalidate cached lighting and meshes.
    pub fn set(&mut self, idx: usize, block: B) -> bool {
        if self.blocks[idx] == block {
            false
        } else {
            self.blocks[idx] = block;
            true
        }
    }
}
