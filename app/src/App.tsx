import { QueryClientProvider } from "@tanstack/react-query";
import { useEffect } from "react";

import { listenToJobs } from "./api/events";
import { queryClient } from "./api/queries";
import { CloseQuestion } from "./components/CloseQuestion";
import { CloudQuestion } from "./components/CloudQuestion";
import { Toast } from "./components/Toast";
import { SCREENS } from "./screens";
import { useAppStore } from "./store/app";

/** Shows the open screen. */
export function App() {
  const screen = useAppStore((state) => state.screen);
  useEffect(listenToJobs, []);
  const Current = SCREENS[screen];
  return (
    <QueryClientProvider client={queryClient}>
      <Current key={screen} />
      <CloudQuestion />
      <Toast />
      <CloseQuestion />
    </QueryClientProvider>
  );
}
