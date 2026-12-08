// Same input, physical i64 layout, eight passes and checked semantics as Fastc.
// LOOP selects a conventional explicit loop instead of lazy iterators.
fn calculate(a: &[i64]) -> i64 {
    #[cfg(not(loop_baseline))]
    {
        a.iter().copied()
            .filter(|&x| (0..100).contains(&x))
            .map(|x| x * 2 + 5)
            .filter(|&x| x < 150)
            .map(|x| x * 3)
            .fold(0, |acc, x| acc + x)
    }
    #[cfg(loop_baseline)]
    {
        let mut sum = 0;
        for &x in a {
            if (0..100).contains(&x) {
                let y = x * 2 + 5;
                if y < 150 {
                    sum += y * 3;
                }
            }
        }
        sum
    }
}

fn main() {
    let mut a = Vec::<i64>::new();
    let mut state = 12345i64;
    for _ in 0..4_000_000 {
        state = (state * 48271) % 2147483647;
        a.push(state % 200 - 50);
    }
    let mut total = 0i64;
    for _ in 0..8 {
        total += calculate(&a);
    }
    println!("{total}");
}
