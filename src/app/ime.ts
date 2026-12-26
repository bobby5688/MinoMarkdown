/**
 * Whether a key press belongs to an input method, such as the Enter that takes a candidate. WebKit ends the
 * composition before it sends that key, so `isComposing` is already false then and only the key code 229 tells.
 */
export function isImeKey({ nativeEvent }: { nativeEvent: KeyboardEvent }): boolean {
  return nativeEvent.isComposing || nativeEvent.keyCode === 229
}
