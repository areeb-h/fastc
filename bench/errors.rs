// Error handling, Rust style: Result, an error enum, `?` with From.

#[allow(dead_code)]
enum Error<'a> {
    Parse { line: usize, text: &'a str },
    TooBig { value: i64 },
}

fn parse(line: usize, s: &str) -> Result<i64, Error<'_>> {
    s.parse::<i64>().map_err(|_| Error::Parse { line, text: s })
}

fn limited<'a>(n: i64) -> Result<i64, Error<'a>> {
    if n > 900000 {
        return Err(Error::TooBig { value: n });
    }
    Ok(n)
}

fn score(line: usize, s: &str) -> Result<i64, Error<'_>> {
    Ok(limited(parse(line, s)?)? % 1000)
}

fn step(line: usize, s: &str) -> Result<i64, Error<'_>> {
    Ok(score(line, s)? + 1)
}

fn main() {
    let n = 200000usize;
    let xs: Vec<String> = (0..n as i64)
        .map(|i| if i % 10 == 7 { format!("x{i}") } else { format!("{}", i * 7919 % 1000000) })
        .collect();
    let (mut sum, mut bad, mut big) = (0i64, 0i64, 0i64);
    for _ in 0..50 {
        for i in 0..n {
            match step(i, &xs[i]) {
                Ok(v) => sum += v,
                Err(Error::Parse { .. }) => bad += 1,
                Err(Error::TooBig { .. }) => big += 1,
            }
        }
    }
    println!("{sum} {bad} {big}");
}
