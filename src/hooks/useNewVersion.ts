import { useCallback, useEffect, useState } from "react";
import { picturesSaved } from "../components/Pictures";
import { api } from "../lib/api";
import type { AppError } from "../lib/types";

export interface NewVersion {
  /** Null if this is the newest version. */
  version: string | null;
  installing: boolean;
  /** Why the last attempt failed. */
  error: string | null;
  install: () => Promise<void>;
}

/** A newer version of LOADO, and how to get it. */
export function useNewVersion(): NewVersion {
  const [version, setVersion] = useState<string | null>(null);
  const [installing, setInstalling] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const unlisten = api.onNewVersion(setVersion);
    void api.newVersion().then(setVersion, () => {});
    return () => void unlisten.then((off) => off());
  }, []);

  const install = useCallback(async () => {
    setError(null);
    setInstalling(true);
    try {
      await picturesSaved();
      // If all goes well, LOADO ends here and comes back as the new version.
      await api.installNewVersion();
    } catch (e) {
      const running = (e as AppError).code === "downloads_running";
      setError(running ? "Erst müssen die Downloads fertig sein." : "Das hat nicht geklappt. Versuche es später noch einmal.");
    }
    setInstalling(false);
  }, []);

  return { version, installing, error, install };
}
