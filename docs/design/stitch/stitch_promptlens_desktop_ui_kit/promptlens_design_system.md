---
name: "PromptLens — Precision Developer Workbench"
description: "Ultra-lightweight native Windows GPUI desktop design system inspired by Raycast/Spotlight and Linear/Zed, pairing crisp 1px hairline borders with ice-blue keyboard focus accents."
---

## Overview

PromptLens is an ultra-lightweight, keyboard-first native Windows desktop application built in Rust (GPUI). Its aesthetic merges the immediate floating command-bar ergonomics of Raycast/Spotlight with the precision developer workbench clarity of Linear and Zed. Every surface is flat, crisp, and distraction-free—zero website headers, zero marketing footers, zero neon gradients, and zero decorative clutter.

The primary experience is Dark Mode, designed for long coding sessions alongside terminals and IDEs, with a pixel-consistent Light Mode counterpart for bright environments.

## Colors

PromptLens uses a **neutral carbon and graphite** surface hierarchy (`#0B0B0D` → `#111114` → `#17171C`) with zero blue cast, separated by crisp `1px` zinc hairline borders (`#27272F`). The primary accent is a **Warm Tangerine / Coral** (`#FB923C` in Dark Mode, `#9A3412` in Light Mode), reserved sparingly for keyboard focus rings, active navigation indicators, active mode pills, the primary CTA button, and the minimal geometric lens icon.

- **Accent & Focus:** `#FB923C` (Dark) / `#9A3412` (Light), with a subtle tint (`bg-dark-primary/12` or `bg-dark-primary/15`) for active pills and selected items, and `ring-dark-primary/25` for the floating command bar's subtle luminous edge.
- **Semantic Status:** Dark uses Success (`#34D399`), Warning (`#FBBF24`), and Danger (`#F87171`) with `on-semantic` (`#0B0B0D`); Light uses Success (`#065F46`), Warning (`#92400E`), and Danger (`#B91C1C`) with `on-semantic` (`#FFFFFF`) strictly for connection dots, secret-masking shields, diff counts, and destructive actions.

```yaml
colors:
  dark:
    primary: "#FB923C"
    primary-text: "#FB923C"
    on-primary: "#0B0B0D"
    surface: "#0B0B0D"
    on-surface: "#F4F4F5"
    sidebar: "#111114"
    on-sidebar: "#F4F4F5"
    card: "#17171C"
    on-card: "#F4F4F5"
    hover: "#202027"
    border-subtle: "#27272F"
    border-control: "#63636E"
    text-secondary: "#A1A1AA"
    text-muted: "#8E8E99"
    success: "#34D399"
    warning: "#FBBF24"
    danger: "#F87171"
    on-semantic: "#0B0B0D"
  light:
    primary: "#9A3412"
    primary-text: "#9A3412"
    on-primary: "#FFFFFF"
    surface: "#FAFAFA"
    on-surface: "#18181B"
    sidebar: "#F4F4F5"
    on-sidebar: "#18181B"
    card: "#FFFFFF"
    on-card: "#18181B"
    hover: "#F0F0F3"
    border-subtle: "#D4D4D8"
    border-control: "#76767F"
    text-secondary: "#52525B"
    text-muted: "#63636D"
    success: "#065F46"
    warning: "#92400E"
    danger: "#B91C1C"
    on-semantic: "#FFFFFF"
```

## Typography

UI copy uses **Inter** (`13px` base, `12px` labels, `11px` minimum micro-badges), providing clean legibility across dense developer controls. File paths, keyboard shortcut keycaps (`Ctrl+Enter`, `Esc`, `Ctrl+/`, `Ctrl+K`), diff counters, and code tokens use **JetBrains Mono** (`12px` and `11px`) with `tabular-nums`.

```yaml
typography:
  headline-lg:
    fontFamily: "Inter"
    fontSize: 18px
    fontWeight: 600
    lineHeight: 24px
    letterSpacing: -0.2px
  headline-md:
    fontFamily: "Inter"
    fontSize: 15px
    fontWeight: 600
    lineHeight: 20px
    letterSpacing: -0.15px
  title-md:
    fontFamily: "Inter"
    fontSize: 13px
    fontWeight: 600
    lineHeight: 18px
    letterSpacing: -0.1px
  body-md:
    fontFamily: "Inter"
    fontSize: 13px
    fontWeight: 400
    lineHeight: 20px
    letterSpacing: 0px
  body-sm:
    fontFamily: "Inter"
    fontSize: 12px
    fontWeight: 400
    lineHeight: 18px
    letterSpacing: 0px
  label-md:
    fontFamily: "Inter"
    fontSize: 12px
    fontWeight: 500
    lineHeight: 16px
    letterSpacing: 0px
  label-sm:
    fontFamily: "Inter"
    fontSize: 11px
    fontWeight: 500
    lineHeight: 14px
    letterSpacing: 0.2px
  mono-md:
    fontFamily: "JetBrains Mono"
    fontSize: 12px
    fontWeight: 400
    lineHeight: 18px
    letterSpacing: 0px
  mono-sm:
    fontFamily: "JetBrains Mono"
    fontSize: 11px
    fontWeight: 500
    lineHeight: 14px
    letterSpacing: 0px
```

## Layout & Spacing

Desktop-first `1440×900` native Windows workbench with a fixed `200px` left sidebar, custom minimal titlebar (`40px` height), and fluid multi-column content panes. The Floating Command Bar uses a centered `760px`-wide overlay container. Spacing follows a tight `4px` base grid (`4px`, `8px`, `12px`, `16px`, `24px`) suited to high-density developer tools.

```yaml
spacing:
  gutter-xs: 4px
  gutter-sm: 8px
  gutter-md: 12px
  gutter-lg: 16px
  gutter-xl: 24px
  section: 32px
  sidebar: 200px
```

## Elevation & Depth

PromptLens relies on **tonal layering** and **crisp `1px` hairline borders** (`#262C3A` Dark / `#E2E8F0` Light) rather than heavy drop shadows. In the Full Workbench, depth steps from app canvas (`#0E1015`) to sidebar (`#14171F`) to elevated cards/composer (`#181C25`). Soft ambient shadows and a subtle `1px` cyan luminous border (`rgba(56, 189, 248, 0.35)`) are reserved exclusively for the Floating Command Bar overlay and dropdown popovers.

## Shapes

Corner radii are taut and geometric, matching native Windows 11 / GPUI surfaces:

- **Floating Command Bar:** `14px` (`rounded-lg`)
- **Cards, Composer & Panes:** `10px` (`rounded-md`)
- **Buttons, Inputs & Keycaps:** `6px` (`rounded-sm`)
- **Status Pills & Mode Chips:** `9999px` (`rounded-full`)

```yaml
rounded:
  sm: 6px
  DEFAULT: 10px
  md: 10px
  lg: 14px
  full: 9999px
```

## Motion & Micro-interaction

Motion is instantaneous and mechanical—reflective of a native Rust/GPUI app. Hover and focus ring transitions land in `80ms`, and floating overlays appear in `140ms` with crisp deceleration. Nothing bounces or loops.

```yaml
motion:
  state-change:
    duration: 80ms
    delay: 0ms
    timingFunction: ease-out
  surface-enter:
    duration: 140ms
    delay: 0ms
    timingFunction: cubic-bezier(0.16, 1, 0.3, 1)
  surface-exit:
    duration: 100ms
    delay: 0ms
    timingFunction: ease-in
```

## Voice & Content Strategy

All visible UI labels, navigation items, and sample prompts are written in **Brazilian Portuguese (PT-BR)**, keeping **PromptLens** and established developer terms (`git diff`, `AGENTS.md`, `SDD`, `CLI`, `Paste-back`, `Windows Credential Manager`, `SQLite`) untranslated. Copy is concise, technical, and action-oriented (`Colar na janela anterior`, `Disparar CLI`, `Melhorar`).

## Components

Component implementations live as individual HTML sticker sheet files in
`components/`. Each file contains the canonical, styled HTML components with
`<!-- COMPONENT: name -->` comment markers. Read each file before use.

- **Button** → `@components/button.html` — `button-primary`, `button-icon`, `button-with-icon`
- **Card** → `@components/card.html` — `card-elevated`, `card-action`, `card-interactive`, `card-interactive-2`
- **Chip** → `@components/chip.html` — `chip-action`, `chip-input`, `chip-with-icon`
- **Input Field** → `@components/input-field.html` — `input-field-text`, `input-field-icon`
- **Toggle** → `@components/toggle.html` — `toggle-standard`, `toggle-label`, `toggle-description`
