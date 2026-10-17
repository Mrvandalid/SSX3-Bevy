//! The Luno virtual machine (`luno_run`, `0x222818`), transcribed: typed
//! 12-byte values in registers, tables, script functions and native calls
//! with tagged arguments. Spec: `docs/code/scripts.md`.

use std::sync::{Arc, Mutex};

use ssx3_formats::world::script::Script;

/// A value: the game's 8-byte value and u32 type (0 nil, 1 integer, 2 float,
/// 3 an integer kind compared unsigned, 4 a table, 5 a function).
#[derive(Debug, Clone, Default)]
pub enum Value {
    #[default]
    Nil,
    Int(i32),
    Float(f32),
    Kind(u32),
    Table(Arc<Mutex<Table>>),
    Func(FuncRef),
}

/// The wire form of values (`ssx3_formats::wire`): a table by its
/// identity, as the machine keeps it (two places holding one table hold
/// the same one read back: [`key_eq`] compares tables so). Each table is
/// numbered as first met, its entries written then; met again, its number
/// alone. Within one [`wire_scope`].
mod wire {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    use serde::de::Error as _;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    use super::{FuncRef, Table, Value};

    thread_local! {
        static WRITTEN: RefCell<HashMap<usize, u32>> = RefCell::new(HashMap::new());
        static READ: RefCell<Vec<Arc<Mutex<Table>>>> = const { RefCell::new(Vec::new()) };
    }

    /// `f` with the tables' numbering fresh, cleared after.
    pub fn scope<R>(f: impl FnOnce() -> R) -> R {
        let clear = || {
            WRITTEN.with(|w| w.borrow_mut().clear());
            READ.with(|r| r.borrow_mut().clear());
        };
        clear();
        let r = f();
        clear();
        r
    }

    /// A table's number, read: a number not met before is a new table,
    /// made now (so an entry of its own holding it finds it).
    struct Id(u32);

    impl<'de> Deserialize<'de> for Id {
        fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Id, D::Error> {
            let id = u32::deserialize(d)?;
            READ.with(|r| {
                let mut r = r.borrow_mut();
                if id as usize == r.len() {
                    r.push(Arc::new(Mutex::new(Table { buckets: Vec::new() })));
                }
                if id as usize >= r.len() { Err(D::Error::custom(format!("table {id} out of order"))) } else { Ok(Id(id)) }
            })
        }
    }

    #[derive(Serialize)]
    enum Out<'a> {
        Nil,
        Int(i32),
        Float(f32),
        Kind(u32),
        Table(u32, Option<&'a [Vec<(Value, Value)>]>),
        Func(FuncRef),
    }

    #[derive(Deserialize)]
    enum In {
        Nil,
        Int(i32),
        Float(f32),
        Kind(u32),
        Table(Id, Option<Vec<Vec<(Value, Value)>>>),
        Func(FuncRef),
    }

    impl Serialize for Value {
        fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
            match self {
                Value::Nil => Out::Nil.serialize(s),
                Value::Int(x) => Out::Int(*x).serialize(s),
                Value::Float(x) => Out::Float(*x).serialize(s),
                Value::Kind(x) => Out::Kind(*x).serialize(s),
                Value::Func(f) => Out::Func(*f).serialize(s),
                Value::Table(t) => {
                    let key = Arc::as_ptr(t) as usize;
                    let (id, first) = WRITTEN.with(|w| {
                        let mut w = w.borrow_mut();
                        let n = w.len() as u32;
                        match w.get(&key) {
                            Some(&id) => (id, false),
                            None => {
                                w.insert(key, n);
                                (n, true)
                            }
                        }
                    });
                    if !first {
                        return Out::Table(id, None).serialize(s);
                    }
                    let t = t.lock().map_err(|_| serde::ser::Error::custom("a table locked"))?;
                    Out::Table(id, Some(&t.buckets)).serialize(s)
                }
            }
        }
    }

    impl<'de> Deserialize<'de> for Value {
        fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Value, D::Error> {
            Ok(match In::deserialize(d)? {
                In::Nil => Value::Nil,
                In::Int(x) => Value::Int(x),
                In::Float(x) => Value::Float(x),
                In::Kind(x) => Value::Kind(x),
                In::Func(f) => Value::Func(f),
                In::Table(Id(id), buckets) => {
                    let t = READ.with(|r| r.borrow()[id as usize].clone());
                    if let Some(b) = buckets {
                        t.lock().map_err(|_| D::Error::custom("a table locked"))?.buckets = b;
                    }
                    Value::Table(t)
                }
            })
        }
    }
}

/// `f` with the wire form's table numbering fresh ([`wire`]): every write
/// or read of values (a whole snapshot) in one.
pub fn wire_scope<R>(f: impl FnOnce() -> R) -> R {
    wire::scope(f)
}

/// A function of a script: the script's index among the location's and the
/// function's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FuncRef {
    pub script: usize,
    pub func: u32,
}

impl Value {
    /// `newtable`'s (32 slots).
    pub fn new_table() -> Value {
        Value::Table(Arc::new(Mutex::new(Table::default())))
    }

    /// A table of `n` slots (`luno_tableref_new`): a location's 64
    /// (`wscript_table_make`), a process's or a touch's 8.
    pub fn new_table_slots(n: usize) -> Value {
        Value::Table(Arc::new(Mutex::new(Table::with_slots(n))))
    }

    /// The value as a save state writes and reads it back
    /// (`luno_value_save`, `luno_value_load` `0x225CE8`): a table a new
    /// one of 32 slots holding its entries' copies ([`Table::reloaded`]),
    /// so a table referred to twice comes back as two; anything else as
    /// it is. A table that holds itself (the game would recurse without
    /// end) comes back nil.
    pub fn saved_copy(&self) -> Value {
        self.reloaded(false)
    }

    /// A table kept at its own size (a location's or a process's table:
    /// `luno_table_load` keeps the handle's mask), else [`Self::saved_copy`].
    pub fn saved_table(&self) -> Value {
        self.reloaded(true)
    }

    fn reloaded(&self, keep_size: bool) -> Value {
        match self {
            Value::Table(t) => match t.try_lock() {
                Ok(t) => {
                    let n = if keep_size { t.buckets.len() } else { 32 };
                    Value::Table(Arc::new(Mutex::new(t.reloaded(n))))
                }
                Err(_) => Value::Nil,
            },
            v => v.clone(),
        }
    }

    fn type_id(&self) -> u32 {
        match self {
            Value::Nil => 0,
            Value::Int(_) => 1,
            Value::Float(_) => 2,
            Value::Kind(_) => 3,
            Value::Table(_) => 4,
            Value::Func(_) => 5,
        }
    }

    /// The value word as the game holds it.
    fn raw(&self) -> u32 {
        match *self {
            Value::Int(v) => v as u32,
            Value::Float(v) => v.to_bits(),
            Value::Kind(v) => v,
            _ => 0,
        }
    }

    /// `jt`/`jf`: nil is false, numbers by being non-zero, the rest true.
    pub fn truthy(&self) -> bool {
        match *self {
            Value::Nil => false,
            Value::Int(v) => v != 0,
            Value::Float(v) => v != 0.0,
            Value::Kind(v) => v != 0,
            _ => true,
        }
    }

    /// As an integer (floats truncated), for natives.
    pub fn as_int(&self) -> Option<i32> {
        match *self {
            Value::Int(v) => Some(v),
            Value::Kind(v) => Some(v as i32),
            Value::Float(v) => Some(v as i32),
            _ => None,
        }
    }

    /// As a float (integers converted), for natives.
    pub fn as_float(&self) -> Option<f32> {
        match *self {
            Value::Float(v) => Some(v),
            Value::Int(v) => Some(v as f32),
            Value::Kind(v) => Some(v as f32),
            _ => None,
        }
    }
}

/// The comparisons (ops 3–8): the same type compares the value words as
/// signed integers (floats too); a float against an integer as floats; an
/// integer against a float with the float truncated; an integer against a
/// kind unsigned; anything else is false.
fn compare(b: &Value, c: &Value, op: fn(i64, i64) -> bool, fop: fn(f32, f32) -> bool) -> bool {
    match (b, c) {
        _ if b.type_id() == c.type_id() => op(b.raw() as i32 as i64, c.raw() as i32 as i64),
        (Value::Float(x), Value::Int(y)) => fop(*x, *y as f32),
        (Value::Int(x), Value::Float(y)) => op(*x as i64, *y as i32 as i64),
        (Value::Int(x), Value::Kind(y)) => op(*x as u32 as i64, *y as i64),
        _ => false,
    }
}

/// The arithmetic (ops 0xC–0xF): the result takes B's type when B and C are
/// integers or floats (C converted to it); two kinds give a kind; else nil.
fn arith(b: &Value, c: &Value, int: fn(i32, i32) -> Option<i32>, float: fn(f32, f32) -> f32) -> Value {
    match (b, c) {
        (Value::Float(x), Value::Float(y)) => Value::Float(float(*x, *y)),
        (Value::Int(x), Value::Int(y)) => int(*x, *y).map_or(Value::Nil, Value::Int),
        (Value::Kind(x), Value::Kind(y)) => int(*x as i32, *y as i32).map_or(Value::Nil, |v| Value::Kind(v as u32)),
        (Value::Float(x), Value::Int(y)) => Value::Float(float(*x, *y as f32)),
        (Value::Int(x), Value::Float(y)) => int(*x, *y as i32).map_or(Value::Nil, Value::Int),
        _ => Value::Nil,
    }
}

/// A table (`cLunoTable`, docs/code/luno-2.md *Values, tables and the
/// call*): `n` slots, a key in slot `payload % (n − 1)` (the payload's bits,
/// unsigned: an integer 1 and a float 1.0 land apart), each slot a head and
/// the entries chained behind it. A bucket here is its head (index 0, empty
/// while its value is nil) and its chain in order.
#[derive(Debug)]
pub struct Table {
    buckets: Vec<Vec<(Value, Value)>>,
}

impl Default for Table {
    /// `newtable`'s 32 slots.
    fn default() -> Self {
        Table::with_slots(32)
    }
}

/// An entry's key `e` against the key looked for `k` (`0x225290`,
/// `0x225380`): the same type by the payload's bits; a float entry against
/// an integer key as floats; an integer entry against a float key with the
/// float truncated; a kind entry against an integer key by bits; nothing
/// else (an integer entry never matches a kind key).
fn key_eq(e: &Value, k: &Value) -> bool {
    match (e, k) {
        (Value::Table(x), Value::Table(y)) => Arc::ptr_eq(x, y),
        (Value::Func(x), Value::Func(y)) => x == y,
        _ if e.type_id() == k.type_id() => e.raw() == k.raw(),
        (Value::Float(x), Value::Int(y)) => *x == *y as f32,
        (Value::Int(x), Value::Float(y)) => *x == *y as i32,
        (Value::Kind(x), Value::Int(y)) => *x == *y as u32,
        _ => false,
    }
}

impl Table {
    /// `luno_table_alloc` (`0x224E98`): `n` empty slots, the mask n − 1
    /// (the bucket's modulus, so the last slot is never used).
    pub fn with_slots(n: usize) -> Self {
        Table { buckets: vec![vec![(Value::Nil, Value::Nil)]; n.max(2)] }
    }

    fn bucket(&self, key: &Value) -> usize {
        // A table's or a function's payload is a pointer in the game; the
        // port has none and buckets them in slot 0 (no script keys by one).
        (key.raw() % (self.buckets.len() as u32 - 1)) as usize
    }

    /// `luno_table_save` (`0x225828`) then `luno_table_load` (`0x2259F0`)
    /// into a table of `n` slots: every entry whose value isn't nil, slot
    /// by slot and head first, set again in that order. So entries an
    /// emptied head had hidden come back into view.
    pub fn reloaded(&self, n: usize) -> Table {
        let mut t = Table::with_slots(n);
        for chain in &self.buckets {
            for (k, v) in chain.iter().filter(|(_, v)| !matches!(v, Value::Nil)) {
                t.set(k.saved_copy(), v.saved_copy());
            }
        }
        t
    }

    /// `luno_table_get` (`0x225290`): an empty head is nil at once, even
    /// with entries chained behind it; else the first entry that matches.
    pub fn get(&self, key: &Value) -> Value {
        let chain = &self.buckets[self.bucket(key)];
        if matches!(chain[0].1, Value::Nil) {
            return Value::Nil;
        }
        chain.iter().find(|(k, _)| key_eq(k, key)).map(|(_, v)| v.clone()).unwrap_or_default()
    }

    /// `luno_table_set` (`0x225380`): a nil key does nothing. An empty head
    /// takes the key and value; a matching head has its value replaced, nil
    /// emptying it (which hides its chain from every get); a matching
    /// chained entry has its value replaced, and set to nil it is destroyed
    /// **with every entry after it** (`luno_entry_destroy` follows the link
    /// the set didn't clear, `0x2256C0`–`0x2256E4`: the game's use of freed
    /// memory, whose observable part is that those entries are gone); no
    /// match appends the pair unless the value is nil.
    pub fn set(&mut self, key: Value, value: Value) {
        if matches!(key, Value::Nil) {
            return;
        }
        let b = self.bucket(&key);
        let chain = &mut self.buckets[b];
        if matches!(chain[0].1, Value::Nil) {
            chain[0] = (key, value);
            return;
        }
        match chain.iter().position(|(k, _)| key_eq(k, &key)) {
            Some(0) => chain[0].1 = value,
            Some(i) if matches!(value, Value::Nil) => chain.truncate(i),
            Some(i) => chain[i].1 = value,
            None if matches!(value, Value::Nil) => {}
            None => chain.push((key, value)),
        }
    }
}

/// A native call's argument: the parameter it sets (its tag) and the value.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Arg {
    pub tag: u8,
    pub value: Value,
}

/// What runs the natives (the table at `0x441B38`).
pub trait Host {
    fn native(&mut self, index: u8, args: &[Arg]) -> Value;
}

/// Calls are cut off past this depth, and runs past this many instructions
/// (the game has no limit; a loop that never ends would hang it).
const MAX_DEPTH: usize = 32;
const MAX_STEPS: usize = 1_000_000;

/// Runs `func` of script `script` (`luno_call`, `0x222500`; `0x222690` from
/// a script): register 0 the environment `env`, register 1 the argument;
/// returns the result.
pub fn call(scripts: &[Script], f: FuncRef, env: &Value, arg: Value, host: &mut dyn Host) -> Value {
    let mut steps = 0;
    run(scripts, f, env, arg, host, 0, &mut steps)
}

fn run(scripts: &[Script], f: FuncRef, env: &Value, arg: Value, host: &mut dyn Host, depth: usize, steps: &mut usize) -> Value {
    let Some(script) = scripts.get(f.script) else { return Value::Nil };
    let (Some(func), Some(first)) = (script.functions.get(f.func as usize), script.functions.first()) else { return Value::Nil };
    if depth > MAX_DEPTH {
        return Value::Nil;
    }
    // The register count is function 0's, whichever runs (`0x222690`).
    let mut r: Vec<Value> = vec![Value::Nil; (first.registers as usize).max(2)];
    r[0] = env.clone();
    r[1] = arg;
    let mut args: Vec<Arg> = Vec::with_capacity(func.args as usize);
    let code = &script.code;
    let mut pc = func.start as usize;
    let mut result = Value::Nil;
    let reg = |r: &Vec<Value>, i: u32| r.get(i as usize).cloned().unwrap_or_default();
    while pc < code.len() {
        *steps += 1;
        if *steps > MAX_STEPS {
            break;
        }
        let w = code[pc];
        let (op, a, b, c) = (w & 0xFF, (w >> 8) & 0xFF, (w >> 16) & 0xFF, w >> 24);
        let next = code.get(pc + 1).copied().unwrap_or(0);
        pc += 1;
        let set = |r: &mut Vec<Value>, i: u32, v: Value| {
            if let Some(slot) = r.get_mut(i as usize) {
                *slot = v;
            }
        };
        match op {
            0x00 => pc = (w >> 16) as usize,
            0x01 if reg(&r, a).truthy() => pc = (w >> 16) as usize,
            0x02 if !reg(&r, a).truthy() => pc = (w >> 16) as usize,
            0x01 | 0x02 => {}
            0x03..=0x08 => {
                let (x, y) = (reg(&r, b), reg(&r, c));
                let v = match op {
                    0x03 => compare(&x, &y, |p, q| p == q, |p, q| p == q),
                    0x04 => compare(&x, &y, |p, q| p != q, |p, q| p != q),
                    0x05 => compare(&x, &y, |p, q| p >= q, |p, q| p >= q),
                    0x06 => compare(&x, &y, |p, q| p > q, |p, q| p > q),
                    0x07 => compare(&x, &y, |p, q| p <= q, |p, q| p <= q),
                    _ => compare(&x, &y, |p, q| p < q, |p, q| p < q),
                };
                set(&mut r, a, Value::Int(i32::from(v)));
            }
            0x09 => {
                let (x, y) = (reg(&r, b), reg(&r, c));
                let v = match (&x, &y) {
                    (_, Value::Nil) => !matches!(x, Value::Nil) && x.raw() != 0,
                    (Value::Nil, _) => false,
                    _ => x.raw() != 0 || y.raw() != 0,
                };
                set(&mut r, a, Value::Int(i32::from(v)));
            }
            0x0A => {
                let (x, y) = (reg(&r, b), reg(&r, c));
                let v = !matches!(x, Value::Nil) && !matches!(y, Value::Nil) && x.raw() != 0 && y.raw() != 0;
                set(&mut r, a, Value::Int(i32::from(v)));
            }
            0x0B | 0x13 => {
                let v = reg(&r, b);
                set(&mut r, a, v);
            }
            0x0C..=0x0F => {
                let (x, y) = (reg(&r, b), reg(&r, c));
                let v = match op {
                    0x0C => arith(&x, &y, |p, q| Some(p.wrapping_add(q)), |p, q| p + q),
                    0x0D => arith(&x, &y, |p, q| Some(p.wrapping_sub(q)), |p, q| p - q),
                    0x0E => arith(&x, &y, |p, q| Some(p.wrapping_mul(q)), |p, q| p * q),
                    // The integer divide traps on 0 in the game.
                    _ => arith(&x, &y, |p, q| p.checked_div(q), |p, q| p / q),
                };
                set(&mut r, a, v);
            }
            0x10 | 0x1E => set(&mut r, a, Value::Nil),
            0x11 => {
                let v = match (reg(&r, b), reg(&r, c)) {
                    (Value::Int(x), Value::Int(y)) => x.checked_rem(y).map_or(Value::Nil, Value::Int),
                    _ => Value::Nil,
                };
                set(&mut r, a, v);
            }
            0x12 | 0x1C => {
                if let Value::Table(t) = reg(&r, a) {
                    t.lock().unwrap_or_else(|e| e.into_inner()).set(reg(&r, b), reg(&r, c));
                }
                if op == 0x1C
                    && let Some(Value::Int(n)) = r.get_mut(b as usize)
                {
                    *n += 1;
                }
            }
            0x14 => {
                set(&mut r, a, Value::Kind(next));
                pc += 1;
            }
            0x15 | 0x16 => {
                set(&mut r, a, Value::Int(next as i32));
                pc += 1;
            }
            0x17 => {
                set(&mut r, a, Value::Float(f32::from_bits(next)));
                pc += 1;
            }
            0x18 => {
                let v = match reg(&r, b) {
                    Value::Table(t) => t.lock().unwrap_or_else(|e| e.into_inner()).get(&reg(&r, c)),
                    _ => Value::Nil,
                };
                set(&mut r, a, v);
            }
            0x19 => set(&mut r, a, Value::new_table()),
            0x1B => {
                if let Value::Func(g) = reg(&r, b) {
                    let v = run(scripts, g, &r[0].clone(), reg(&r, c), host, depth + 1, steps);
                    set(&mut r, a, v);
                }
            }
            0x1D => {
                set(&mut r, a, Value::Func(FuncRef { script: f.script, func: next }));
                pc += 1;
            }
            0x1F => {
                result = reg(&r, a);
                break;
            }
            0x20 => args.push(Arg { tag: a as u8, value: reg(&r, b) }),
            0x21 => {
                let n = (c as usize).min(args.len());
                let taken = args.split_off(args.len() - n);
                let v = host.native(b as u8, &taken);
                set(&mut r, a, v);
            }
            0x22 => {
                let v = match reg(&r, b) {
                    Value::Int(x) => Value::Int(i32::from(x == 0)),
                    Value::Float(x) => Value::Int(i32::from(x == 0.0)),
                    _ => Value::Nil,
                };
                set(&mut r, a, v);
            }
            0x23 => {
                let v = match reg(&r, b) {
                    Value::Int(x) => Value::Int(x.wrapping_neg()),
                    Value::Float(x) => Value::Float(-x),
                    _ => Value::Nil,
                };
                set(&mut r, a, v);
            }
            0x24 => {
                // While R[A] is within R[B] (by the step's sign) it steps
                // and jumps to the next word; else it goes on past it.
                let (x, limit, step) = (reg(&r, a), reg(&r, b), reg(&r, c));
                let down = compare(&step, &Value::Float(0.0), |p, q| p < q, |p, q| p < q);
                let within = if down { compare(&limit, &x, |p, q| p <= q, |p, q| p <= q) } else { compare(&x, &limit, |p, q| p <= q, |p, q| p <= q) };
                if within {
                    let v = arith(&x, &step, |p, q| Some(p.wrapping_add(q)), |p, q| p + q);
                    set(&mut r, a, v);
                    pc = next as usize;
                } else {
                    pc += 1;
                }
            }
            0x25 | 0x27 => {
                args.push(Arg { tag: a as u8, value: Value::Int(next as i32) });
                pc += 1;
            }
            0x26 => {
                args.push(Arg { tag: a as u8, value: Value::Float(f32::from_bits(next)) });
                pc += 1;
            }
            0x28 => args.push(Arg { tag: a as u8, value: Value::Int(b as i32) }),
            0x29 => args.push(Arg { tag: a as u8, value: Value::Float(b as f32) }),
            0x2A => break,
            _ => {}
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use ssx3_formats::world::script::Function;

    struct Log(Vec<(u8, Vec<Arg>)>);
    impl Host for Log {
        fn native(&mut self, index: u8, args: &[Arg]) -> Value {
            self.0.push((index, args.to_vec()));
            Value::Int(7)
        }
    }

    fn op(op: u32, a: u32, b: u32, c: u32) -> u32 {
        op | a << 8 | b << 16 | c << 24
    }

    #[test]
    fn natives_take_tagged_arguments_and_loops_count() {
        // r2 = 0; r3 = 3 (limit); r4 = 1 (step); loop: native 9 (tag 0 = r2) while r2 <= 3.
        let code = vec![
            op(0x15, 2, 0, 0),
            0,
            op(0x15, 3, 0, 0),
            3,
            op(0x15, 4, 0, 0),
            1,
            op(0x24, 2, 3, 4),
            9,
            op(0x2A, 0, 0, 0),
            op(0x20, 0, 2, 0),
            op(0x21, 5, 9, 1),
            op(0x00, 0, 6, 0),
        ];
        let script = Script { code, functions: vec![Function { start: 0, registers: 6, args: 2 }] };
        let mut log = Log(Vec::new());
        call(&[script], FuncRef { script: 0, func: 0 }, &Value::new_table(), Value::Nil, &mut log);
        // The test runs before the step: r2 = 1, 2, 3, 4 reach the body.
        let seen: Vec<i32> = log.0.iter().map(|(_, a)| a[0].value.as_int().unwrap()).collect();
        assert_eq!(seen, vec![1, 2, 3, 4]);
        assert!(log.0.iter().all(|(i, a)| *i == 9 && a[0].tag == 0));
    }

    #[test]
    fn same_type_floats_compare_as_integers() {
        // −1.0 vs 0.5: as words, −1.0 (sign bit) is the smaller signed integer.
        assert!(compare(&Value::Float(-1.0), &Value::Float(0.5), |p, q| p < q, |p, q| p < q));
        // −2.0 vs −1.0: as words −2.0 is the larger, unlike the floats.
        assert!(!compare(&Value::Float(-2.0), &Value::Float(-1.0), |p, q| p < q, |p, q| p < q));
        assert!(compare(&Value::Float(1.5), &Value::Int(1), |p, q| p > q, |p, q| p > q));
        assert!(!compare(&Value::Int(1), &Value::Float(1.5), |p, q| p < q, |p, q| p < q));
    }

    #[test]
    fn a_saved_table_is_a_copy_and_shows_what_its_head_hid() {
        let v = Value::new_table_slots(8);
        let Value::Table(t) = &v else { unreachable!() };
        // 1 and 8 share bucket 1 of 7; the head emptied hides 8.
        t.lock().unwrap().set(Value::Int(1), Value::Int(10));
        t.lock().unwrap().set(Value::Int(8), Value::Int(80));
        t.lock().unwrap().set(Value::Int(1), Value::Nil);
        assert!(matches!(t.lock().unwrap().get(&Value::Int(8)), Value::Nil));
        let saved = v.saved_table();
        let Value::Table(c) = &saved else { unreachable!() };
        assert!(!Arc::ptr_eq(t, c));
        assert_eq!(c.lock().unwrap().buckets.len(), 8);
        assert!(matches!(c.lock().unwrap().get(&Value::Int(8)), Value::Int(80)));
        t.lock().unwrap().set(Value::Int(2), Value::Int(20));
        assert!(matches!(c.lock().unwrap().get(&Value::Int(2)), Value::Nil));
    }

    #[test]
    fn tables_bucket_by_the_payloads_bits() {
        let mut t = Table::default();
        // 1 and 1.0 (0x3F800000 % 31 = 24) land in different buckets: no
        // mixed match.
        assert_eq!(0x3F80_0000u32 % 31, 24);
        t.set(Value::Int(1), Value::Int(10));
        assert!(matches!(t.get(&Value::Float(1.0)), Value::Nil));
        // 54 and 54.0 (0x42580000) share bucket 23: they match there, the
        // float key truncated against an integer entry.
        t.set(Value::Int(54), Value::Int(540));
        assert!(matches!(t.get(&Value::Float(54.0)), Value::Int(540)));
        // 24 sits in 1.0's bucket: 1.0 doesn't match it.
        t.set(Value::Int(24), Value::Int(240));
        assert!(matches!(t.get(&Value::Float(1.0)), Value::Nil));
        // An integer entry never matches a kind key; a kind entry an
        // integer key does.
        t.set(Value::Kind(5), Value::Int(50));
        assert!(matches!(t.get(&Value::Int(5)), Value::Int(50)));
        t.set(Value::Int(6), Value::Int(60));
        assert!(matches!(t.get(&Value::Kind(6)), Value::Nil));
    }

    #[test]
    fn a_nil_head_hides_its_chain_and_a_chained_delete_takes_the_rest() {
        // 3, 34, 65, 96 share bucket 3 of 31.
        let mut t = Table::default();
        for k in [3, 34, 65, 96] {
            t.set(Value::Int(k), Value::Int(k * 10));
        }
        // Deleting 34 destroys 65 and 96 behind it.
        t.set(Value::Int(34), Value::Nil);
        assert!(matches!(t.get(&Value::Int(3)), Value::Int(30)));
        assert!(matches!(t.get(&Value::Int(65)), Value::Nil));
        assert!(matches!(t.get(&Value::Int(96)), Value::Nil));
        t.set(Value::Int(65), Value::Int(1));
        // The head set to nil hides 65; another key then fills the head.
        t.set(Value::Int(3), Value::Nil);
        assert!(matches!(t.get(&Value::Int(65)), Value::Nil));
        t.set(Value::Int(127), Value::Int(2));
        assert!(matches!(t.get(&Value::Int(65)), Value::Int(1)));
        assert!(matches!(t.get(&Value::Int(127)), Value::Int(2)));
    }
}
