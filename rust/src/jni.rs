//! JNI surface used by the Android Kotlin layer (`EngineHolder.kt`).

use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use jni::objects::{GlobalRef, JClass, JObject, JString, JValue};
use jni::sys::{jboolean, jlong, jstring};
use jni::{JNIEnv, JavaVM};

use crate::engine::{Engine, SocketProtector};
use crate::mapped_dns::MappedDnsResolver;

struct JniEngine {
    engine: Engine,
}

static ENGINES: OnceLock<Mutex<HashMap<jlong, Arc<JniEngine>>>> = OnceLock::new();
static NEXT_ID: AtomicI64 = AtomicI64::new(1);

fn engines() -> &'static Mutex<HashMap<jlong, Arc<JniEngine>>> {
    ENGINES.get_or_init(|| Mutex::new(HashMap::new()))
}

fn lookup(handle: jlong) -> Option<Arc<JniEngine>> {
    engines().lock().ok()?.get(&handle).cloned()
}

fn throw(env: &mut JNIEnv, msg: &str) {
    let _ = env.throw_new("java/lang/RuntimeException", msg);
}

fn read_string(env: &mut JNIEnv, value: &JString) -> Result<String, String> {
    env.get_string(value)
        .map(|s| s.into())
        .map_err(|e| format!("invalid Java string: {e}"))
}

fn new_string(env: &mut JNIEnv, value: &str) -> jstring {
    match env.new_string(value) {
        Ok(s) => s.into_raw(),
        Err(e) => {
            throw(env, &format!("cannot create Java string: {e}"));
            std::ptr::null_mut()
        }
    }
}

struct JniProtector {
    vm: JavaVM,
    obj: GlobalRef,
}

impl SocketProtector for JniProtector {
    fn protect(&self, fd: i32) -> bool {
        // Callbacks can run on Rust/Tokio worker threads that the JVM does not
        // know. Attach for the duration of the call and detach on guard drop,
        // so local references are released and no JVM thread is leaked.
        let Ok(mut guard) = self.vm.attach_current_thread() else { return false };
        // Always run the callback in a local-reference frame. If the current
        // thread was already attached (for example a Java caller thread), this
        // prevents local references from accumulating across many calls.
        let result = guard.with_local_frame(4, |env| -> Result<bool, jni::errors::Error> {
            match env.call_method(self.obj.as_obj(), "protect", "(I)Z", &[JValue::Int(fd)]) {
                Ok(v) => Ok(v.z().unwrap_or(false)),
                Err(_) => {
                    // A Kotlin/VpnService exception must not remain pending on
                    // a reused thread. Treat it as a failed protection.
                    let _ = env.exception_clear();
                    Ok(false)
                }
            }
        });
        match result {
            Ok(ok) => ok,
            Err(_) => {
                let _ = guard.exception_clear();
                false
            }
        }
    }
}

struct JniMappedDnsResolver {
    vm: JavaVM,
    obj: GlobalRef,
}

impl MappedDnsResolver for JniMappedDnsResolver {
    fn lookup_mapped_dns(&self, ip: &str) -> String {
        // Same scoped-attachment rule as protect(): callbacks may arrive on
        // Tokio worker threads, so attach/detach around the call and use a
        // local-reference frame to release every temporary Java string.
        let Ok(mut guard) = self.vm.attach_current_thread() else { return String::new() };
        let result = guard.with_local_frame(8, |env| -> Result<String, jni::errors::Error> {
            let jip = match env.new_string(ip) {
                Ok(s) => s,
                Err(_) => {
                    let _ = env.exception_clear();
                    return Ok(String::new());
                }
            };
            let value = match env.call_method(
                self.obj.as_obj(),
                "lookupMappedDNS",
                "(Ljava/lang/String;)Ljava/lang/String;",
                &[JValue::Object(&jip)],
            ) {
                Ok(v) => v,
                Err(_) => {
                    let _ = env.exception_clear();
                    return Ok(String::new());
                }
            };
            let obj = match value.l() {
                Ok(o) => o,
                Err(_) => {
                    let _ = env.exception_clear();
                    return Ok(String::new());
                }
            };
            if obj.is_null() {
                return Ok(String::new());
            }
            let jstr = JString::from(obj);
            let parsed = match env.get_string(&jstr) {
                Ok(s) => Ok(s.into()),
                Err(_) => {
                    let _ = env.exception_clear();
                    Ok(String::new())
                }
            };
            parsed
        });
        match result {
            Ok(host) => host,
            Err(_) => {
                let _ = guard.exception_clear();
                String::new()
            }
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_emmaneyboy_multdnstt_engine_RustNative_nativeNewEngine(
    mut env: JNIEnv,
    _class: JClass,
    config: JString,
) -> jlong {
    let config_json = match read_string(&mut env, &config) {
        Ok(s) => s,
        Err(e) => {
            throw(&mut env, &e);
            return 0;
        }
    };
    match Engine::new(&config_json) {
        Ok(engine) => {
            let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
            if let Ok(mut map) = engines().lock() {
                map.insert(id, Arc::new(JniEngine { engine }));
            }
            id
        }
        Err(e) => {
            throw(&mut env, &e);
            0
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_emmaneyboy_multdnstt_engine_RustNative_nativeSetProtector(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    protector: JObject,
) {
    let Some(entry) = lookup(handle) else {
        throw(&mut env, "engine handle is closed");
        return;
    };
    if protector.is_null() {
        entry.engine.set_protector(None);
        return;
    }
    match (env.get_java_vm(), env.new_global_ref(&protector)) {
        (Ok(vm), Ok(obj)) => entry.engine.set_protector(Some(Arc::new(JniProtector { vm, obj }))),
        (Err(e), _) | (_, Err(e)) => throw(&mut env, &format!("cannot install socket protector: {e}")),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_emmaneyboy_multdnstt_engine_RustNative_nativeSetMappedDnsResolver(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    resolver: JObject,
) {
    let Some(entry) = lookup(handle) else {
        throw(&mut env, "engine handle is closed");
        return;
    };
    if resolver.is_null() {
        entry.engine.set_mapped_dns_resolver(None);
        return;
    }
    match (env.get_java_vm(), env.new_global_ref(&resolver)) {
        (Ok(vm), Ok(obj)) => entry
            .engine
            .set_mapped_dns_resolver(Some(Arc::new(JniMappedDnsResolver { vm, obj }))),
        (Err(e), _) | (_, Err(e)) => throw(&mut env, &format!("cannot install mapped-DNS resolver: {e}")),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_emmaneyboy_multdnstt_engine_RustNative_nativeStart(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
) {
    let Some(entry) = lookup(handle) else {
        throw(&mut env, "engine handle is closed");
        return;
    };
    if let Err(e) = entry.engine.start() {
        throw(&mut env, &e);
    }
}

#[no_mangle]
pub extern "system" fn Java_com_emmaneyboy_multdnstt_engine_RustNative_nativeStop(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
) {
    let Some(entry) = lookup(handle) else { return };
    if let Err(e) = entry.engine.stop() {
        throw(&mut env, &e);
    }
}

#[no_mangle]
pub extern "system" fn Java_com_emmaneyboy_multdnstt_engine_RustNative_nativeClose(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
) {
    let entry = match engines().lock() {
        Ok(mut map) => map.remove(&handle),
        Err(_) => None,
    };
    if let Some(entry) = entry {
        if let Err(e) = entry.engine.close() {
            throw(&mut env, &e);
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_emmaneyboy_multdnstt_engine_RustNative_nativeIsRunning(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jboolean {
    let Some(entry) = lookup(handle) else { return 0 };
    entry.engine.is_running() as jboolean
}

#[no_mangle]
pub extern "system" fn Java_com_emmaneyboy_multdnstt_engine_RustNative_nativeUpdateConfig(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    config: JString,
) -> jstring {
    let Some(entry) = lookup(handle) else {
        throw(&mut env, "engine handle is closed");
        return std::ptr::null_mut();
    };
    let config_json = match read_string(&mut env, &config) {
        Ok(s) => s,
        Err(e) => {
            throw(&mut env, &e);
            return std::ptr::null_mut();
        }
    };
    match entry.engine.update_config(&config_json) {
        Ok(report) => new_string(&mut env, &report),
        Err(e) => {
            throw(&mut env, &e);
            std::ptr::null_mut()
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_emmaneyboy_multdnstt_engine_RustNative_nativeSnapshot(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jstring {
    let Some(entry) = lookup(handle) else { return new_string(&mut env, "{}") };
    new_string(&mut env, &entry.engine.snapshot())
}

#[no_mangle]
pub extern "system" fn Java_com_emmaneyboy_multdnstt_engine_RustNative_nativeDrainLogs(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jstring {
    let Some(entry) = lookup(handle) else { return new_string(&mut env, "[]") };
    new_string(&mut env, &entry.engine.drain_logs())
}

#[no_mangle]
pub extern "system" fn Java_com_emmaneyboy_multdnstt_engine_RustNative_nativeResetStats(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) {
    if let Some(entry) = lookup(handle) {
        entry.engine.reset_stats();
    }
}

#[no_mangle]
pub extern "system" fn Java_com_emmaneyboy_multdnstt_engine_RustNative_nativePing(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    request: JString,
) -> jstring {
    let Some(entry) = lookup(handle) else {
        throw(&mut env, "engine handle is closed");
        return std::ptr::null_mut();
    };
    let request_json = match read_string(&mut env, &request) {
        Ok(s) => s,
        Err(e) => {
            throw(&mut env, &e);
            return std::ptr::null_mut();
        }
    };
    new_string(&mut env, &entry.engine.ping(&request_json))
}

#[no_mangle]
pub extern "system" fn Java_com_emmaneyboy_multdnstt_engine_RustNative_nativeNotifyNetworkChange(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) {
    if let Some(entry) = lookup(handle) {
        entry.engine.notify_network_change();
    }
}

#[no_mangle]
pub extern "system" fn Java_com_emmaneyboy_multdnstt_engine_RustNative_nativeReconnectAll(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) {
    if let Some(entry) = lookup(handle) {
        entry.engine.reconnect_all();
    }
}

#[no_mangle]
pub extern "system" fn Java_com_emmaneyboy_multdnstt_engine_RustNative_nativeRecoverClone(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    id: JString,
) -> jboolean {
    let Some(entry) = lookup(handle) else { return 0 };
    let id = match read_string(&mut env, &id) {
        Ok(s) => s,
        Err(e) => {
            throw(&mut env, &e);
            return 0;
        }
    };
    entry.engine.recover_clone(&id) as jboolean
}
