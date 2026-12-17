# Keep stack traces and names shared with native code readable.
-dontobfuscate
# The Rust import transaction calls this method by name.
-keepclassmembers class supply.notes.devkeyboard.VocabFiles {
    public java.lang.String save(java.lang.String, java.lang.String);
}
