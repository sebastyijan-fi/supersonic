import reactHooks from "eslint-plugin-react-hooks";
import tseslint from "typescript-eslint";

export default tseslint.config(
  { ignores: ["dist", "src-tauri", "backend"] },
  ...tseslint.configs.recommended,
  reactHooks.configs.flat.recommended,
);
