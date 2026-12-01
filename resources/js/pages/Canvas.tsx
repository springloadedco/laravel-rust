import { Head } from '@inertiajs/react'
import { useEffect, useRef, useState } from 'react'

// PICO-8's palette. Index 0 is the background.
const PALETTE = [
    '#000000', '#1d2b53', '#7e2553', '#008751', '#ab5236', '#5f574f', '#c2c3c7', '#fff1e8',
    '#ff004d', '#ffa300', '#ffec27', '#00e436', '#29adff', '#83769c', '#ff77a8', '#ffccaa',
]

type Stats = { viewers: number; pixelsPlaced: number; requests: number; memory: number; uptime: number }

type Props = { size: number; pixels: string; stats: Stats; renderMicros: number }

const SCALE = 5

export default function Canvas({ size, pixels, stats: initialStats, renderMicros }: Props) {
    const canvas = useRef<HTMLCanvasElement>(null)
    const painting = useRef(false)
    const last = useRef<{ x: number; y: number } | null>(null)
    const [color, setColor] = useState(8)
    const [stats, setStats] = useState(initialStats)
    const [live, setLive] = useState(false)
    const [limited, setLimited] = useState(false)

    // The server's canvas as last heard, so a rejected pixel can be put back.
    const known = useRef(pixels.split('').map((c) => parseInt(c, 16)))

    const draw = (x: number, y: number, c: number) => {
        const context = canvas.current!.getContext('2d')!
        context.fillStyle = PALETTE[c]
        context.fillRect(x, y, 1, 1)
    }

    const drawAll = (hex: string) => {
        for (let i = 0; i < hex.length; i++) draw(i % size, Math.floor(i / size), parseInt(hex[i], 16))
    }

    useEffect(() => {
        drawAll(pixels)

        const events = new EventSource('/events')
        events.onopen = () => setLive(true)
        events.onerror = () => setLive(false)
        events.addEventListener('pixel', (event) => {
            const [x, y, c] = (event as MessageEvent).data.split(',').map(Number)
            known.current[y * size + x] = c
            draw(x, y, c)
        })
        events.addEventListener('canvas', (event) => {
            const hex = (event as MessageEvent).data
            known.current = hex.split('').map((c: string) => parseInt(c, 16))
            drawAll(hex)
        })
        events.addEventListener('stats', (event) => setStats(JSON.parse((event as MessageEvent).data)))

        return () => events.close()
    }, [])

    const paint = (event: React.PointerEvent<HTMLCanvasElement>) => {
        const rect = canvas.current!.getBoundingClientRect()
        const x = Math.floor(((event.clientX - rect.left) / rect.width) * size)
        const y = Math.floor(((event.clientY - rect.top) / rect.height) * size)
        if (x < 0 || y < 0 || x >= size || y >= size) return

        // Fill in the pixels between pointer events, which skip some on a quick drag...
        const from = last.current ?? { x, y }
        const steps = Math.max(Math.abs(x - from.x), Math.abs(y - from.y))
        for (let step = last.current ? 1 : 0; step <= steps; step++) {
            place(Math.round(from.x + ((x - from.x) * step) / (steps || 1)), Math.round(from.y + ((y - from.y) * step) / (steps || 1)))
        }
        last.current = { x, y }
    }

    const place = async (x: number, y: number) => {
        draw(x, y, color)
        const response = await fetch('/api/pixels', {
            method: 'POST',
            headers: { 'Content-Type': 'application/json', Accept: 'application/json' },
            body: JSON.stringify({ x, y, color }),
        })
        if (!response.ok) draw(x, y, known.current[y * size + x])
        if (response.status === 429) {
            setLimited(true)
            setTimeout(() => setLimited(false), 1500)
        }
    }

    return (
        <main className="page">
            <Head title="Live canvas · Laravel for Rust" />
            <header>
                <p className="eyebrow">Laravel for Rust</p>
                <h1>Paint together, live.</h1>
                <p className="lede">
                    Everyone on this page shares one 128×128 canvas. Every pixel streams to every visitor over
                    server-sent events from one Rust process on Laravel Cloud.
                </p>
            </header>

            <div className="board">
                <canvas
                    ref={canvas}
                    width={size}
                    height={size}
                    style={{ width: size * SCALE, height: size * SCALE }}
                    onPointerDown={(event) => {
                        painting.current = true
                        last.current = null
                        event.currentTarget.setPointerCapture(event.pointerId)
                        paint(event)
                    }}
                    onPointerMove={(event) => painting.current && paint(event)}
                    onPointerUp={() => (painting.current = false)}
                />
                {limited && <div className="limited">Slow down — 60 pixels a second</div>}
            </div>

            <div className="palette" role="radiogroup" aria-label="Color">
                {PALETTE.map((hex, index) => (
                    <button
                        key={hex}
                        role="radio"
                        aria-checked={index === color}
                        aria-label={hex}
                        className={index === color ? 'swatch selected' : 'swatch'}
                        style={{ background: hex }}
                        onClick={() => setColor(index)}
                    />
                ))}
            </div>

            <footer className="stats">
                <span className={live ? 'dot live' : 'dot'} />
                <Stat value={stats.viewers.toLocaleString()} label={stats.viewers === 1 ? 'person here' : 'people here'} />
                <Stat value={stats.pixelsPlaced.toLocaleString()} label="pixels placed" />
                <Stat value={stats.requests.toLocaleString()} label="requests served" />
                <Stat value={`${(stats.memory / 1024 / 1024).toFixed(1)} MB`} label="server memory" />
                <Stat value={`${renderMicros} µs`} label="to build this page" />
            </footer>

            <style>{CSS}</style>
        </main>
    )
}

function Stat({ value, label }: { value: string; label: string }) {
    return (
        <span className="stat">
            <strong>{value}</strong> {label}
        </span>
    )
}

const CSS = `
    body { margin: 0; background: #0b0b0f; color: #e8e8ee; font-family: ui-sans-serif, system-ui, sans-serif; }
    .page { max-width: 680px; margin: 0 auto; padding: 40px 20px 56px; }
    .eyebrow { color: #f53003; font-weight: 700; letter-spacing: .08em; text-transform: uppercase; font-size: 12px; margin: 0; }
    h1 { font-size: 36px; margin: 6px 0 10px; letter-spacing: -.02em; }
    .lede { color: #a0a0ab; line-height: 1.55; margin: 0 0 24px; }
    .board { position: relative; width: fit-content; max-width: 100%; }
    canvas { display: block; max-width: 100%; height: auto !important; aspect-ratio: 1; image-rendering: pixelated;
        border: 1px solid #2a2a33; border-radius: 6px; cursor: crosshair; touch-action: none; background: #000; }
    .limited { position: absolute; left: 50%; top: 12px; transform: translateX(-50%); background: #f53003; color: #fff;
        padding: 6px 12px; border-radius: 999px; font-size: 13px; font-weight: 600; }
    .palette { display: grid; grid-template-columns: repeat(16, 1fr); gap: 6px; margin: 16px 0 24px; max-width: 642px; }
    .swatch { aspect-ratio: 1; border: 2px solid #2a2a33; border-radius: 6px; cursor: pointer; padding: 0; }
    .swatch.selected { border-color: #fff; transform: scale(1.12); }
    .stats { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 20px; font-size: 13px; color: #8a8a96;
        border-top: 1px solid #22222a; padding-top: 16px; font-variant-numeric: tabular-nums; }
    .stat strong { color: #e8e8ee; font-weight: 600; }
    .dot { width: 8px; height: 8px; border-radius: 50%; background: #55555f; }
    .dot.live { background: #00e436; box-shadow: 0 0 8px #00e436; }
`
