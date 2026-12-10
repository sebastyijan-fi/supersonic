// What the app asks of the machine it runs on, apart from the node:
// choosing files, and files dropped on the window.
import { createContext, useContext } from "react";

export interface Files {
  chooseAudio(): Promise<string[]>;
  chooseImage(): Promise<string | null>;
  /** A folder of masters, to read as a release. */
  chooseFolder(): Promise<string | null>;
  /** Calls `dropped` with the paths of files dropped on the window.
   * Returns a function that stops it. */
  onDrop(dropped: (paths: string[]) => void): () => void;
  /** Opens a web address in the user's browser. Callers pass only
   * addresses that went through `safeUrl`. */
  openExternal(url: string): void;
}

export const tauriFiles: Files = {
  async chooseAudio() {
    const { open } = await import("@tauri-apps/plugin-dialog");
    const chosen = await open({
      multiple: true,
      filters: [{ name: "Lossless audio", extensions: ["wav", "flac", "aif", "aiff"] }],
    });
    return chosen ?? [];
  },
  async chooseImage() {
    const { open } = await import("@tauri-apps/plugin-dialog");
    return await open({
      multiple: false,
      filters: [{ name: "Cover art", extensions: ["png", "jpg", "jpeg"] }],
    });
  },
  async chooseFolder() {
    const { open } = await import("@tauri-apps/plugin-dialog");
    return await open({ multiple: false, directory: true });
  },
  openExternal(url) {
    void import("@tauri-apps/plugin-opener").then(({ openUrl }) => openUrl(url));
  },
  onDrop(dropped) {
    let stop: (() => void) | undefined;
    let over = false;
    void import("@tauri-apps/api/webview").then(({ getCurrentWebview }) =>
      getCurrentWebview()
        .onDragDropEvent((event) => {
          if (event.payload.type === "drop") dropped(event.payload.paths);
        })
        .then((unlisten) => {
          if (over) unlisten();
          else stop = unlisten;
        }),
    );
    return () => {
      over = true;
      stop?.();
    };
  },
};

/** For a plain browser, which cannot give a page real paths: made-up
 * ones, good enough for the mock node. */
export const sampleFiles: Files = {
  chooseAudio: async () => ["/music/harbour/01 Harbour.wav", "/music/harbour/02 Breakwater.flac"],
  chooseImage: async () => "/music/harbour/cover.png",
  chooseFolder: async () => "/music/Night Ferry",
  onDrop: () => () => {},
  openExternal: (url) => void window.open(url, "_blank", "noopener,noreferrer"),
};

const FilesContext = createContext<Files>(sampleFiles);
export const FilesProvider = FilesContext.Provider;
export const useFiles = () => useContext(FilesContext);
