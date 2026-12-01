import { ReactNode } from 'react'

import { track } from '../../exhibits/fathom'
import { REPOSITORY, SPRINGLOADED } from '../links'

/** Who built this and where the code is, with room for one more link. */
export function Credit({ children }: { children?: ReactNode }) {
    return (
        <p className="credit">
            Built by <a href={SPRINGLOADED} onClick={() => track('Visit springloaded.co')}>Springloaded</a> on Laravel for Rust.{' '}
            <a href={REPOSITORY} onClick={() => track('See the code')}>See the code</a>
            {children ? <> · {children}</> : '.'}
        </p>
    )
}
