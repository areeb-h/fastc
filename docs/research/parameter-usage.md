# Parameter usage facts

Expose function-local syntactic read/write facts in declared parameter order using the existing HIR effect walker. These facts do not establish nonescape, alias safety, ownership transfer or borrow eligibility. Returned, forwarded and captured values can all count as reads. No lowering changes. Local validation pending.
