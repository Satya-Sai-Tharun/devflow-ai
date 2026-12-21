# shadcn/ui swap

**Status:** Approved by the owner and built, 2026-12-21.

## Decisions

- Every primitive in `frontend/` comes from `components/ui/` in the shadcn/ui pattern, on `radix-ui` and `class-variance-authority`. The owner chose "Same look, new parts": layout and the tokens in `Design-system.md` do not change.
- The Content Security Policy stays `style-src 'self'`. Where a Radix part would need more, the part is used differently:
  - `DialogPrimitive.Overlay` adds a `<style>` element to lock scrolling. The backdrop is a plain element and `globals.css` locks scrolling with `html:has(...)`.
  - Radix writes style attributes into server-rendered radio buttons. The theme choice renders in the browser only, where the same styles go through the CSSOM.
- Dialogs open from state, not from a Radix trigger, so `DialogContent` returns focus to the element that had it.
- `StatusBadge` stays as it was.

## Proof

`frontend/e2e/`: every test fails on a Content Security Policy console message; `a11y.spec.ts` covers dialog focus, scroll lock, Esc and the backdrop click, radio arrows, the collapsible sections and reduced motion.
