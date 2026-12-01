export const SPRINGLOADED = 'https://springloaded.co'
export const REPOSITORY = 'https://github.com/springloadedco/laravel-rust'
export const LARAVEL_RUST = 'https://crates.io/crates/laravel-rust'

/** A time as minutes and seconds, such as 1:07. */
export function clock(seconds: number) {
    const whole = Math.ceil(seconds)
    return `${Math.floor(whole / 60)}:${String(whole % 60).padStart(2, '0')}`
}
