import logotype from '@springloadedco/brand/svg/springloaded-logotype.svg?raw'

/** Springloaded's logotype from the brand package, in the current text colour. Size it by height. */
export function Logotype({ className }: { className?: string }) {
    return <span role="img" aria-label="Springloaded" className={className} dangerouslySetInnerHTML={{ __html: logotype }} />
}
