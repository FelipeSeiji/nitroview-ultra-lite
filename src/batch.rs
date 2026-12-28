// Linux x86-64, one reader per X connection. Peek at complete X11 packets
// before consuming them. Leave keys, selection data and replies in the socket.
pub fn damage(fd: usize, event: &mut [u8; 32], limit: usize) {
    let mut packet = [0u8; 32];
    for _ in 0..limit {
        let n: isize;
        unsafe {
            core::arch::asm!("syscall",inlateout("rax")45usize=>n,in("rdi")fd,
              in("rsi")packet.as_mut_ptr(),in("rdx")32usize,in("r10")0x42usize,
              in("r8")0usize,in("r9")0usize,lateout("rcx")_,lateout("r11")_,options(nostack));
        }
        if n != 32 || !matches!(packet[0] & 127, 12 | 22) {
            break;
        }
        let mut at = 0;
        while at < 32 {
            let got: isize;
            unsafe {
                core::arch::asm!("syscall",inlateout("rax")0usize=>got,in("rdi")fd,
                  in("rsi")packet.as_mut_ptr().add(at),in("rdx")32-at,
                  lateout("rcx")_,lateout("r11")_,options(nostack));
            }
            if got == -4 {
                continue;
            }
            if got <= 0 {
                super::exit(1)
            }
            at += got as usize;
        }
        if packet[0] & 127 == 22 || event[0] & 127 != 22 {
            *event = packet;
        }
    }
}
