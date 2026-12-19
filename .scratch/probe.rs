// Uses about 4 MB of the main thread's stack, 64 kB a call, and says so at the end.
#[inline(never)]
fn down(left: usize) -> u64 {
    let mut page = [0u8; 64 * 1024];
    std::hint::black_box(&mut page)[left] = 1;
    let below = if left == 0 { 0 } else { down(left - 1) };
    below + u64::from(std::hint::black_box(&page)[left])
}
fn main() {
    println!("ALIVE after {} calls of 64 kB on the main thread", down(63));
}
