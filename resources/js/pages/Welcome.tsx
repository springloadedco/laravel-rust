import { Head, usePage } from '@inertiajs/react'
import { useState } from 'react'

export default function Welcome({ greeting }: { greeting: string }) {
    const { appName } = usePage<{ appName: string }>().props
    const [count, setCount] = useState(0)

    return (
        <main style={{ fontFamily: 'system-ui, sans-serif', maxWidth: 560, margin: '96px auto', padding: '0 24px' }}>
            <Head title="Welcome" />
            <p style={{ color: '#f53003', fontWeight: 600, letterSpacing: '.04em', textTransform: 'uppercase', fontSize: 13 }}>
                {appName}
            </p>
            <h1 style={{ fontSize: 40, margin: '8px 0 16px' }}>{greeting}</h1>
            <p style={{ color: '#555', lineHeight: 1.6 }}>
                This page is a React component rendered through Inertia. The route, props, and shared
                data come from a Rust handler in <code>src/main.rs</code>.
            </p>
            <button onClick={() => setCount(count + 1)} style={{ marginTop: 16, padding: '8px 16px', fontSize: 16 }}>
                Clicked {count} {count === 1 ? 'time' : 'times'}
            </button>
        </main>
    )
}
