# Rust JNI bridge declared in EngineHolder.kt (com.emmaneyboy.multdnstt.engine.RustNative)
-keep class com.emmaneyboy.multdnstt.engine.RustNative { *; }
-keep class com.emmaneyboy.multdnstt.engine.SocketProtector { *; }
-keep class com.emmaneyboy.multdnstt.engine.MappedDNSResolver { *; }

# Rust callback implementations
-keepclassmembers class * implements com.emmaneyboy.multdnstt.engine.SocketProtector {
    public boolean protect(int);
}
-keepclassmembers class * implements com.emmaneyboy.multdnstt.engine.MappedDNSResolver {
    public java.lang.String lookupMappedDNS(java.lang.String);
}

# hev-socks5-tunnel JNI contract (class is looked up by name from JNI_OnLoad)
-keep class hev.htproxy.** { *; }

# Keep all native method bindings
-keepclasseswithmembernames,includedescriptorclasses class * {
    native <methods>;
}

# Kotlin serialization
-keepattributes *Annotation*, InnerClasses, Signature, EnclosingMethod
-dontnote kotlinx.serialization.**
-keepclassmembers class kotlinx.serialization.json.** {
    *** Companion;
}
-keepclasseswithmembers class kotlinx.serialization.json.** {
    kotlinx.serialization.KSerializer serializer(...);
}
-keep,includedescriptorclasses class com.emmaneyboy.multdnstt.**$$serializer { *; }
-keepclassmembers class com.emmaneyboy.multdnstt.** {
    *** Companion;
}
-keepclasseswithmembers class com.emmaneyboy.multdnstt.** {
    kotlinx.serialization.KSerializer serializer(...);
}

# VpnService / service entry points are referenced from the manifest.
-keep class com.emmaneyboy.multdnstt.vpn.MultDnsttVpnService { *; }

# R8 optimisation settings that are safe for this app (no JNI/reflective
# class-name lookups outside the explicitly kept classes above).
-allowaccessmodification

# Optional dependencies referenced by TLS/HTTP stacks.
-dontwarn org.conscrypt.**
-dontwarn org.bouncycastle.**
-dontwarn org.openjsse.**
-dontwarn org.slf4j.**
-dontwarn javax.annotation.**
-dontwarn kotlinx.coroutines.debug.**
