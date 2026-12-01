import { useState } from 'react'

import { track } from './fathom'

const appearances = [
    { value: 'light', label: 'Light' },
    { value: 'dark', label: 'Dark' },
    { value: 'system', label: 'System' },
] as const

type Appearance = (typeof appearances)[number]['value']

function storedAppearance(): Appearance {
    return (document.cookie.match(/(?:^|; )appearance=(light|dark)(?:;|$)/)?.[1] as Appearance | undefined) ?? 'system'
}

/**
 * Light, dark or the system's setting, as on brand.springloaded.co. The brand stylesheet follows the
 * system unless <html> has a `light` or `dark` class, so this sets that class, and keeps the choice
 * in a cookie that app.html reads before the next page paints.
 */
export function AppearanceToggle() {
    const [appearance, setAppearance] = useState<Appearance>(storedAppearance)

    function choose(next: Appearance) {
        setAppearance(next)
        track(`Choose ${next} appearance`)
        document.cookie = `appearance=${next};path=/;max-age=31536000;SameSite=Lax`
        document.documentElement.classList.toggle('light', next === 'light')
        document.documentElement.classList.toggle('dark', next === 'dark')
    }

    return (
        <fieldset className="appearance">
            <legend>Appearance</legend>
            {appearances.map((option) => (
                <label key={option.value} className={appearance === option.value ? 'is-chosen' : undefined}>
                    <input
                        type="radio"
                        name="appearance"
                        value={option.value}
                        checked={appearance === option.value}
                        onChange={() => choose(option.value)}
                    />
                    {option.label}
                </label>
            ))}
        </fieldset>
    )
}
