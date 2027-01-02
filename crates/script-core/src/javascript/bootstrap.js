// Trusted initialization runs separately, before parsing any user code.
(() => {
    "use strict";
    const { freeze, keys, entries, hasOwn, defineProperty } = Object;
    const { floor, imul } = Math;
    const { apply, construct } = Reflect;
    const isInteger = Number.isSafeInteger;
    const stringify = String;
    const variables = freeze(Object.setPrototypeOf(ctx.vars, null));
    ctx.vars = freeze({
        get: key => variables[key],
        has: key => hasOwn(variables, key),
        keys: () => keys(variables),
        entries: () => entries(variables),
    });
    for (const list of [ctx.speakers, ctx.audience, ctx.recentMessages]) {
        for (const item of list) freeze(item);
        freeze(list);
    }

    // Mulberry32. Every entry point advances the same per-script stream.
    let state = ctx.state;
    delete ctx.state;
    const rand = () => {
        __storyCheck();
        state = (state + 0x6d2b79f5) | 0;
        let x = imul(state ^ state >>> 15, state | 1);
        x ^= x + imul(x ^ x >>> 7, x | 61);
        return ((x ^ x >>> 14) >>> 0) / 4294967296;
    };
    const rollInt = (min, max) => {
        if (!isInteger(min) || !isInteger(max) || max < min) throw RangeError();
        return min + floor(rand() * (max - min + 1));
    };
    defineProperty(Math, "random", { value: rand, configurable: false, writable: false });
    ctx.rand = rand;
    ctx.rollInt = rollInt;
    ctx.roll = sides => rollInt(1, sides);
    freeze(ctx);

    // Guard the actual intrinsics, including aliases obtained from literals.
    // Boa reserves space in several of these before charging loop iterations.
    const limit = size => {
        __storyCheck();
        if (size > 4096) throw RangeError();
    };
    const Base = Array;
    function BoundedArray(...args) {
        if (args.length === 1 && typeof args[0] === "number") limit(args[0]);
        return apply(Base, undefined, args);
    }
    BoundedArray.prototype = Base.prototype;
    Base.prototype.constructor = BoundedArray;
    BoundedArray.isArray = Base.isArray;
    BoundedArray.of = Base.of;
    BoundedArray.from = function(input, map, receiver) {
        const result = [];
        const add = item => {
            const i = result.length;
            limit(i + 1);
            result[i] = map === undefined ? item : apply(map, receiver, [item, i]);
        };
        if (input[Symbol.iterator] != null) {
            for (const item of input) add(item);
        } else {
            const n = +input.length;
            limit(n);
            for (let i = 0; i < n; i++) add(input[i]);
        }
        return result;
    };
    globalThis.Array = BoundedArray;
    const argsList = args => {
        if (!Base.isArray(args)) throw TypeError();
        limit(args.length);
        return args;
    };
    Reflect.apply = (fn, self, args) => apply(fn, self, argsList(args));
    Reflect.construct = (fn, args, target = fn) => construct(fn, argsList(args), target);
    Function.prototype.apply = function(self, args) {
        return apply(this, self, argsList(args ?? []));
    };
    for (const key of ["fill", "sort", "toSorted", "toSpliced", "toReversed", "with",
                       "reverse", "splice", "slice", "map", "filter", "forEach", "reduce",
                       "reduceRight", "indexOf", "lastIndexOf", "find", "findIndex",
                       "findLast", "findLastIndex", "some", "every", "includes", "copyWithin",
                       "push", "unshift", "shift", "concat"]) {
        const method = Base.prototype[key];
        if (method) Base.prototype[key] = function(...args) {
            if (!Base.isArray(this)) throw TypeError();
            let n = this.length;
            if (key === "concat") {
                for (const a of args) {
                    if (a != null && !Base.isArray(a) && a[Symbol.isConcatSpreadable]) throw TypeError();
                    n += Base.isArray(a) ? a.length : 1;
                }
            } else if (key === "push" || key === "unshift") n += args.length;
            limit(n);
            return apply(method, this, args);
        };
    }
    Base.prototype.join = function(separator = ",") {
        if (!Base.isArray(this)) throw TypeError();
        const n = this.length;
        limit(n);
        const sep = stringify(separator);
        let result = "";
        for (let i = 0; i < n; i++) {
            const value = this[i];
            result = __storyCheck(result + (i ? sep : "") + (value == null ? "" : stringify(value)));
        }
        return result;
    };
    for (const key of ["toLocaleString", "flat", "flatMap"]) delete Base.prototype[key];
    String.prototype.concat = function(...parts) {
        let result = stringify(this);
        for (const part of parts) result = __storyCheck(result + stringify(part));
        return result;
    };
    delete String.raw;
    for (const key of ["repeat", "padEnd", "padStart"]) {
        const method = String.prototype[key];
        String.prototype[key] = function(size, fill) {
            const text = stringify(this);
            const n = +size;
            if (n > 65536 || (key === "repeat" && n * text.length > 65536)) throw RangeError();
            return __storyCheck(apply(method, text, [n, fill]));
        };
    }
    for (const key of ["match", "matchAll", "search", "replaceAll"]) delete String.prototype[key];
    // Bound native JSON traversal before Boa reserves space for a sparse
    // array or expands a tree with many references to the same subtree.
    const encode = JSON.stringify;
    JSON.stringify = (value, replacer, space) => {
        let count = 0;
        if (replacer != null && typeof replacer !== "function") throw TypeError();
        return __storyCheck(encode(value, function(key, item) {
            if (replacer) item = apply(replacer, this, [key, item]);
            limit(++count);
            if (Base.isArray(item)) limit(item.length);
            return __storyCheck(item);
        }, space));
    };
    delete Function.prototype.constructor;
    for (const key of ["eval", "Function", "Proxy", "RegExp", "BigInt", "Atomics",
                       "SharedArrayBuffer", "WeakRef", "FinalizationRegistry"]) delete globalThis[key];
    // A spread can consume an entire sparse array in one native opcode.
    const arrayIterator = Object.getPrototypeOf([][Symbol.iterator]());
    const next = arrayIterator.next;
    arrayIterator.next = function() {
        __storyCheck();
        return apply(next, this, []);
    };
})();
