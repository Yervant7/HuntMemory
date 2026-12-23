# HuntMemory - ProGuard & R8 Configuration
# Optimized according to modern AGP and R8 standards

-repackageclasses 'o'
-optimizations !code/simplification/arithmetic
-keepattributes SourceFile,LineNumberTable
-renamesourcefileattribute SourceFile

# ILuaUiCallback proxy methods invoked via JNI env.call_method in Rust (JniAidlUiBridge)
-keepclassmembers class com.yervant.huntmem.ILuaUiCallback$Stub$Proxy {
    public <methods>;
}
