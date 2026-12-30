;; The public download probe pattern. No imports, input, or memory growth.
(module
  (memory (export "memory") 64 64)
  (func (export "fill")
    (local $i i32)
    (loop $next
      (i32.store8 (local.get $i) (local.get $i))
      (local.set $i (i32.add (local.get $i) (i32.const 1)))
      (br_if $next (i32.lt_u (local.get $i) (i32.const 4194304))))))
