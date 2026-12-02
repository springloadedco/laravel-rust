import { Head, Link } from '@inertiajs/react'
import { CSSProperties, useEffect, useRef, useState } from 'react'

import css from '../../css/sand.css?inline'
import { track } from '../exhibits/fathom'
import { count } from '../exhibits/format'
import { Credit } from '../game/components/Credit'
import { Logotype } from '../exhibits/Logotype'
import { SPRINGLOADED, clock } from '../game/links'
import { Minimap } from '../sand/Minimap'
import { useSand } from '../sand/useSand'

/** What a brush can pour, by the numbers in sand/src/lib.rs, in the colors it draws them. */
const ELEMENTS = [
    { element: 2, name: 'Sand', color: '#e6c27a' },
    { element: 3, name: 'Water', color: '#2f7fe0' },
    { element: 4, name: 'Plant', color: '#3fae5a' },
    { element: 5, name: 'Fire', color: '#ff7a1a' },
    { element: 6, name: 'Lava', color: '#e8420f' },
    { element: 1, name: 'Wall', color: '#8b8b98' },
    { element: 0, name: 'Erase', color: '#0b0b11' },
]

/** Small, because everyone here pours into the same world. The server takes up to MAX_RADIUS in sand/src/lib.rs. */
const SIZES = [
    { radius: 1, name: 'Fine brush', dot: '6px' },
    { radius: 2, name: 'Medium brush', dot: '11px' },
    { radius: 3, name: 'Wide brush', dot: '16px' },
]

/** A phone held upright, where the world fills the screen's height and pans sideways. Matches sand.css. */
const UPRIGHT = '(orientation: portrait) and (max-width: 600px)'

/** The countdown to gravity turning over is marked from this many seconds out. */
const SOON = 10

type Props = { width: number; height: number }

export default function SandPage({ width, height }: Props) {
    const world = useRef<HTMLCanvasElement>(null)
    const ghost = useRef<HTMLCanvasElement>(null)
    const about = useRef<HTMLDialogElement>(null)
    const [chosen, setChosen] = useState(ELEMENTS[0])
    const [radius, setRadius] = useState(SIZES[1].radius)
    const { hud, hasFailed, hasPoured, vote } = useSand(world, ghost, { element: chosen.element, radius, color: chosen.color })
    const live = hud?.status === 'live' ? hud : null
    const view = useRef<HTMLDivElement>(null)
    // On a phone held upright, the view starts on the logo in the middle of the world...
    const [pan, setPan] = useState(0.5)
    const [shows, setShows] = useState(1)
    const isUpright = useMedia(UPRIGHT)

    useEffect(() => {
        const measure = () => setShows(Math.min(1, view.current!.clientWidth / world.current!.getBoundingClientRect().width))
        const observer = new ResizeObserver(measure)
        observer.observe(view.current!)

        return () => observer.disconnect()
    }, [])

    useEffect(() => {
        if (hasPoured) track('Pour sand')
    }, [hasPoured])

    return (
        <div className="sand">
            <Head title="Sand · Laravel Rust" />
            <style>{css}</style>

            <nav className="sand-nav">
                <Link href="/">← All exhibits</Link>
                <h1>Sand</h1>
                <a href={SPRINGLOADED} onClick={() => track('Visit springloaded.co')}>
                    <Logotype className="logotype" />
                </a>
            </nav>

            <div className="sand-stage">
                <div ref={view} className="sand-view" style={{ '--aspect': width / height, '--pan': pan } as CSSProperties}>
                    <div className="sand-world">
                        <canvas ref={world} aria-label="A world of sand that everyone here shares. Drag to pour." />
                        <canvas ref={ghost} className="sand-ghost" aria-hidden="true" />
                    </div>

                    {live && (
                        <>
                            <p className="sand-chip is-here">
                                <strong>{count(live.here)}</strong> here
                            </p>
                            <button
                                className={live.secondsToFlip <= SOON ? 'sand-chip is-flip is-soon' : 'sand-chip is-flip'}
                                aria-pressed={live.hasVoted}
                                title="Vote to flip gravity now. It flips once two thirds of the people here vote."
                                onClick={() => {
                                    if (!live.hasVoted) track('Vote to flip gravity')
                                    vote(!live.hasVoted)
                                }}
                            >
                                Gravity flips in <strong>{clock(live.secondsToFlip)}</strong>
                                <span className="sand-vote">
                                    {live.votesNeeded === 1 ? 'Flip now' : `${live.hasVoted ? 'Voted' : 'Flip'} · ${live.votes}/${live.votesNeeded}`}
                                </span>
                            </button>
                            <p className="sand-chip is-sync">
                                In step with the server · <strong>{count(live.checks)}</strong> {live.checks === 1 ? 'check' : 'checks'}
                            </p>
                            {!hasPoured && <p className="sand-hint">Drag to pour</p>}
                            {isUpright && shows < 1 && <Minimap world={world} pan={pan} shows={shows} onPan={setPan} />}
                        </>
                    )}

                    {hasFailed && <p className="sand-veil">This browser couldn't load the world's rules.</p>}
                    {!hasFailed && !live && (
                        <p className="sand-veil">{hud?.status === 'reconnecting' ? 'Getting the world again…' : 'Loading the world…'}</p>
                    )}
                </div>
            </div>

            <div className="sand-tools">
                <div className="sand-elements" role="group" aria-label="What to pour">
                    {ELEMENTS.map((choice) => (
                        <button
                            key={choice.element}
                            className="sand-element"
                            style={{ '--swatch': choice.color } as CSSProperties}
                            aria-pressed={choice === chosen}
                            onClick={() => setChosen(choice)}
                        >
                            {choice.name}
                        </button>
                    ))}
                </div>

                <div className="sand-row">
                    <div className="sand-sizes" role="group" aria-label="Brush size">
                        {SIZES.map((size) => (
                            <button
                                key={size.radius}
                                className="sand-size"
                                style={{ '--dot': size.dot } as CSSProperties}
                                aria-label={size.name}
                                aria-pressed={size.radius === radius}
                                onClick={() => setRadius(size.radius)}
                            />
                        ))}
                    </div>

                    <button className="sand-about" onClick={() => about.current?.showModal()}>
                        How it works
                    </button>
                </div>
            </div>

            <dialog ref={about} className="sand-dialog surface-white" aria-labelledby="sand-about-title">
                <h2 id="sand-about-title">One world, stepped twice</h2>
                <p>
                    Everyone here pours into the same world. The server steps all {count(width * height)} cells 60 times a second.
                    Your browser steps its own copy with the same Rust, built as WebAssembly, so only strokes cross the network.
                    Once a second the two compare a hash of the world.
                </p>
                {live && (
                    <p>
                        Gravity turns over every {live.flipSeconds} seconds, or sooner when two thirds of the people here vote
                        for it, and the walls people drew turn to sand.
                    </p>
                )}
                {live && live.stepMicros > 0 && (
                    <dl>
                        <div>
                            <dt>A step on this device</dt>
                            <dd>{(live.stepMicros / 1000).toFixed(2)} ms</dd>
                        </div>
                        <div>
                            <dt>The server's slowest step this second</dt>
                            <dd>{(live.serverStepMicros / 1000).toFixed(2)} ms</dd>
                        </div>
                        <div>
                            <dt>Times your world has matched the server's</dt>
                            <dd>{count(live.checks)}</dd>
                        </div>
                    </dl>
                )}
                <Credit />
                <form method="dialog">
                    <button className="sand-close">Back to the sand</button>
                </form>
            </dialog>
        </div>
    )
}

/** Whether the page matches a media query, as it changes. */
function useMedia(query: string) {
    const [matches, setMatches] = useState(() => matchMedia(query).matches)

    useEffect(() => {
        const media = matchMedia(query)
        const change = () => setMatches(media.matches)
        media.addEventListener('change', change)
        change()

        return () => media.removeEventListener('change', change)
    }, [query])

    return matches
}
