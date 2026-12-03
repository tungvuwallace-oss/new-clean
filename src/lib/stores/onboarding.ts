import { writable } from "svelte/store";

// Controls the first-run onboarding overlay. Set true to show it (first run, or
// "re-run setup" from Settings). Re-running never resets the Global Index.
export const showOnboarding = writable(false);
