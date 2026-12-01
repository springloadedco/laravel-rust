import { CSSProperties, useRef, useState } from 'react'

import { ExhibitLayout } from '../exhibits/ExhibitLayout'
import { count } from '../exhibits/format'
import { clock } from '../game/links'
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

const SIZES = [
    { radius: 3, name: 'Fine', dot: '6px' },
    { radius: 6, name: 'Medium', dot: '11px' },
    { radius: 12, name: 'Wide', dot: '18px' },
]

export default function SandPage({ cells }: { cells: number }) {
    const canvas = useRef<HTMLCanvasElement>(null)
    const [element, setElement] = useState(ELEMENTS[0].element)
    const [radius, setRadius] = useState(SIZES[1].radius)
    const { hud, hasFailed } = useSand(canvas, { element, radius })

    return (
        <ExhibitLayout>
            <header className="sand-header">
                <h1>Sand</h1>
                <p>One world. Everyone pours into it.</p>
            </header>

            <div className="sand-stage">
                <canvas ref={canvas} aria-label="The shared world of sand. Drag to pour." />
                {hasFailed && <p className="sand-veil">This browser couldn't load the world's rules.</p>}
                {!hasFailed && hud?.status !== 'live' && (
                    <p className="sand-veil">{hud?.status === 'reconnecting' ? 'Getting the world again…' : 'Loading the world…'}</p>
                )}
            </div>

            <div className="tools" role="group" aria-label="What to pour">
                {ELEMENTS.map((choice) => (
                    <button
                        key={choice.element}
                        className="tool"
                        style={{ '--swatch': choice.color } as CSSProperties}
                        aria-pressed={choice.element === element}
                        onClick={() => setElement(choice.element)}
                    >
                        {choice.name}
                    </button>
                ))}
            </div>

            <div className="tools" role="group" aria-label="Brush size">
                {SIZES.map((size) => (
                    <button
                        key={size.radius}
                        className="tool is-size"
                        style={{ '--dot': size.dot } as CSSProperties}
                        aria-pressed={size.radius === radius}
                        onClick={() => setRadius(size.radius)}
                    >
                        {size.name}
                    </button>
                ))}
            </div>

            {hud && hud.status === 'live' && (
                <p className="sand-status">
                    <span>
                        <strong>{count(hud.here)}</strong> here
                    </span>
                    <span>
                        Gravity turns {hud.isUpsideDown ? 'back' : 'over'} in <strong>{clock(hud.secondsToFlip)}</strong>
                    </span>
                    <span>
                        Matched the server <strong>{count(hud.checks)}</strong> {hud.checks === 1 ? 'time' : 'times'}
                    </span>
                </p>
            )}

            <p className="explain">
                The server steps all {count(cells)} cells 60 times a second. Your browser steps its own copy with the same Rust,
                built as WebAssembly, so only strokes cross the network. Once a second the two compare notes.
                {hud && hud.stepMicros > 0 && (
                    <>
                        {' '}
                        A step takes this device <strong>{(hud.stepMicros / 1000).toFixed(2)} ms</strong>.
                    </>
                )}
            </p>
        </ExhibitLayout>
    )
}
