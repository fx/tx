const NAMED =
  /^SyntaxError: The requested module '(?:tx:web|react|react\/jsx-runtime|react-dom|react-dom\/client|https?:\/\/[^/']+\/-\/shell\/[^']*)' (?:does not provide an export named|doesn't provide an export named:) '[^']*'$/u;
const UNNAMED =
  /^SyntaxError: (?:Importing|Indirectly exported) binding name '[^']*' (?:is not found|cannot be resolved by star export entries)\.$/u;

export const missing = (text: string): boolean => NAMED.test(text) || UNNAMED.test(text);
