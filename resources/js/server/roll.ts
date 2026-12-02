/*
  The brand's Roll, from springloaded.co's page changes, for the lines of a certificate that change
  when another server is booted: the old lines leave 10 px upward, and the new ones rise 10 px into
  place. Only `translate` and `opacity` move, so nothing shifts the layout, and with reduced motion
  the lines simply change.
*/

const GLIDE = 'cubic-bezier(0.16, 1, 0.3, 1)'

function lines(root: HTMLElement | null) {
    if (!root || matchMedia('(prefers-reduced-motion: reduce)').matches) return []

    return [...root.querySelectorAll<HTMLElement>('[data-roll]')]
}

/** Lines that share a step in `data-roll` move together. */
function step(line: HTMLElement) {
    return Number(line.dataset.roll)
}

/** The old lines leave over 120 ms, 25 ms apart. Resolves once they're gone, and they stay gone until `rollIn`. */
export async function rollOut(root: HTMLElement | null) {
    const leaving = lines(root).map((line) =>
        line.animate({ opacity: [1, 0], translate: ['0 0', '0 -10px'] }, { duration: 120, delay: step(line) * 25, easing: 'ease-out', fill: 'forwards' }),
    )

    await Promise.all(leaving.map((animation) => animation.finished.catch(() => {})))
}

/** The new lines rise over 360 ms on the glide curve, 30 ms apart, and the highlighter redraws under the new number. */
export function rollIn(root: HTMLElement | null) {
    // Whatever rolled out comes back, even if reduced motion was turned on in between.
    root?.querySelectorAll<HTMLElement>('[data-roll]').forEach((line) => line.getAnimations().forEach((animation) => animation.cancel()))

    lines(root).forEach((line) => {
        line.animate({ opacity: [0, 1], translate: ['0 10px', '0 0'] }, { duration: 360, delay: step(line) * 30, easing: GLIDE, fill: 'backwards' })
    })

    lines(root)
        .flatMap((line) => [...line.querySelectorAll<HTMLElement>('strong')])
        .forEach((stroke) => stroke.animate({ backgroundSize: ['0% 100%', '100% 100%'] }, { duration: 600, delay: 450, easing: GLIDE, fill: 'backwards' }))
}
