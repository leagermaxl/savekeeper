import { SCREENS } from "./screens";
import { useAppStore } from "./store/app";

/** Shows the open screen. */
export function App() {
  const screen = useAppStore((state) => state.screen);
  const Current = SCREENS[screen];
  return <Current key={screen} />;
}
