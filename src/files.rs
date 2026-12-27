use super::*;
// Fixed storage keeps large directories from growing the viewer's heap.
pub struct Files {
    data: [u8; 65536],
    indices: [(u16, u16); 2048],
    pub len: usize,
    used: usize,
}
impl Files {
    pub fn new() -> Self {
        Self {
            data: [0; 65536],
            indices: [(0, 0); 2048],
            len: 0,
            used: 0,
        }
    }
    fn add(&mut self, dir: &[u8], name: &[u8]) -> bool {
        let end = self.used + dir.len() + name.len() + 1;
        if end > 65535 || self.len >= self.indices.len() {
            return false;
        }
        self.indices[self.len] = (self.used as _, end as _);
        self.len += 1;
        let mid = self.used + dir.len();
        self.data[self.used..mid].copy_from_slice(dir);
        self.data[mid..end - 1].copy_from_slice(name);
        self.used = end;
        true
    }
    pub fn path(&self, i: usize) -> &[u8] {
        let (a, b) = self.indices[i];
        &self.data[a as usize..b as usize]
    }
    pub fn append(&mut self, path: &[u8]) -> bool {
        let dir = unsafe { sys(2, path.as_ptr() as _, 65536, 0) };
        let name = &path[..path.len() - 1];
        if dir < 0 {
            return self.add(&[], name);
        }
        let dir = File(dir as usize);
        let mut prefix = [0; 4096];
        if name.len() >= 4096 {
            return false;
        }
        prefix[..name.len()].copy_from_slice(name);
        prefix[name.len()] = 47;
        let start = self.len;
        let mut b = [0u8; 8192];
        loop {
            let n = unsafe { sys(217, dir.0, b.as_mut_ptr() as _, b.len()) };
            if n <= 0 {
                break;
            }
            let mut off = 0;
            while off < n as usize {
                let len = u16::from_le_bytes([b[off + 16], b[off + 17]]) as usize;
                let entry = &b[off..off + len];
                off += len;
                if !matches!(entry[18], 0 | 8 | 10) {
                    continue;
                }
                let f = entry[19..].split(|&v| v == 0).next().unwrap();
                if [b".jpg".as_slice(), b".png", b".jpeg"].iter().any(|ext| {
                    f.len() >= ext.len() && f[f.len() - ext.len()..].eq_ignore_ascii_case(ext)
                }) && !self.add(&prefix[..=name.len()], f)
                {
                    return false;
                }
            }
        }
        let data = &self.data;
        self.indices[start..self.len].sort_unstable_by_key(|&(a, b)| &data[a as usize..b as usize]);
        true
    }
}
