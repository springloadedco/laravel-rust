/** Microseconds as milliseconds with two decimals, such as 9.11. */
export function milliseconds(micros: number) {
    return (micros / 1000).toFixed(2)
}

/** Bytes as whole megabytes. */
export function megabytes(bytes: number) {
    return Math.round(bytes / 1024 / 1024)
}

/** A whole number with separators, such as 48,213. */
export function count(value: number) {
    return value.toLocaleString('en-US')
}

/** Seconds as the two largest units, such as 4 h 12 m, with spaces that don't wrap. */
export function uptime(seconds: number) {
    const days = Math.floor(seconds / 86400)
    const hours = Math.floor((seconds % 86400) / 3600)
    const minutes = Math.floor((seconds % 3600) / 60)

    if (days > 0) return `${days}\u00a0d ${hours}\u00a0h`
    if (hours > 0) return `${hours}\u00a0h ${minutes}\u00a0m`
    if (minutes > 0) return `${minutes}\u00a0m ${seconds % 60}\u00a0s`
    return `${seconds}\u00a0s`
}
