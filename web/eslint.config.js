import { defineConfig } from 'eslint/config';
import reactHooks from 'eslint-plugin-react-hooks';
import tseslint from 'typescript-eslint';

const NO_HTML = 'Render untrusted text as React text nodes. Never build HTML from document or model text.';

export default defineConfig(
  { ignores: ['dist', 'node_modules', 'coverage', 'public'] },
  tseslint.configs.recommended,
  reactHooks.configs.flat.recommended,
  {
    files: ['src/**/*.{ts,tsx}'],
    rules: {
      // Nothing may log: requests carry the API key and responses carry tenant data.
      'no-console': 'error',
      'no-eval': 'error',
      'no-implied-eval': 'error',
      'no-new-func': 'error',
      'no-restricted-syntax': [
        'error',
        { selector: "JSXAttribute[name.name='dangerouslySetInnerHTML']", message: NO_HTML },
        { selector: 'MemberExpression[property.name=/^(innerHTML|outerHTML)$/]', message: NO_HTML },
        {
          selector: 'CallExpression[callee.property.name=/^(insertAdjacentHTML|writeln)$/]',
          message: NO_HTML,
        },
      ],
    },
  },
);
