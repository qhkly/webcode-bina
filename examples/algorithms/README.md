# Bina 入门算法模板 / Beginner algorithm templates

直接用普通 Bina 源码写程序，不需要自己画节点和关系图。
这六个小程序是可运行的参考模板，均由实际 checked 语法和宿主执行。
每个示例的 `main` 都是明确的小型测试，而不是未实现功能的伪代码。

## 先选一个模板

| 文件 | 用途与结果 | 算法复杂度 | 当前执行方式 |
|---|---|---|---|
| [gcd.bina](gcd.bina) | 欧几里得最大公约数；48、18 得到 6；另验 0、相邻斐波那契数 | O(log min(a,b)) 步；递归栈同阶 | 纯 / checked / Rust AOT |
| [prefix-sum.bina](prefix-sum.bina) | 一次前缀和构造，反复查询半开区间；[1,3) 得到 5，空区间为 0 | 构造 O(n)，查询 O(1)，额外 O(n) | 本地 Array / checked |
| [binary-search.bina](binary-search.bina) | 有序数组的 lower_bound，返回第一个 >= key 的下标或长度；含重复、空数组与两端边界，返回 true | O(log n) 查询，递归栈 O(log n) | 本地 Array / checked |
| [stable-dedupe.bina](stable-dedupe.bina) | HashSet 判断是否见过、Vec 保留首次出现顺序；[4,-1,4,0,-1,5] → [4,-1,0,5]，返回 true | 期望 O(n)，额外 O(n) | 本地 Set+Vec / checked |
| [bfs.bina](bfs.bina) | Queue 广度优先遍历，含环和不可达点；源点到节点 3 距离为 2，返回 true | 邻接矩阵 O(V²) 时间、空间；额外 O(V) | 本地 Array+Queue / checked |
| [bit-flags.bina](bit-flags.bina) | 64 位整数状态位：查、置、清、翻转，验证 bit 63，返回 true | 每次位操作 O(1) | 纯 / checked / Rust AOT |

复杂度是算法和当前容器操作的预期成本，不代表这些小样例已经硬跑
到无限规模。解释器仍有 4096 调用/循环计数、32 调用深度等限额；
本地容器也有共享容量上限。GCD 示例刻意约束输入到
0..1,000,000，以便最坏递归深度适合现有额度，并约定 gcd(0,0)=0。
二分的前提是有序数组和合法的半开边界 [lo,hi)；结果等于数组长度
表示没有 >= key 的元素，不是任意 Int 中的魔法哨兵。BFS 的
`visited` 与 `distance` 分开记录，避免把距离 0 混同于不可达。

## 四步跑通

先构建已支持的 CLI（依赖已缓存时可加 `--offline`）：

```sh
cargo build --locked -p binary-grammar-exp --bin bina
target/debug/bina check examples/algorithms/prefix-sum.bina
target/debug/bina run examples/algorithms/prefix-sum.bina
# 5
```

容器前置检查可能显示未链接的精确宿主 imports；这是类型检查成功，
实际可用性以 `run` 或下面 checked 包执行为准。

用同一个源程序存图、编译 checked 包、执行（输出路径需是新的）：

```sh
target/debug/bina store-file examples/algorithms/prefix-sum.bina prefix.bnet
target/debug/bina package-compile-ir prefix.bnet prefix.bpk
target/debug/bina run prefix.bpk
# 5
```

GCD 和 bit-flags 不需要宿主容器，可以使用当前 Rust AOT 路线；
不是在宣称裸 ARM64 或 strict Bina 自举路线支持所有功能：

```sh
target/debug/bina build examples/algorithms/gcd.bina gcd-demo
./gcd-demo
# 6
```

本地 Array/Vec/Map/Set/Queue 程序目前**不能**用该 native build
入口生成独立原生可执行文件；编译会拒绝未链接宿主 imports。
不要通过另造 Rust/C 程序冒充 Bina native 验收。Windows 使用对应
`target/debug/bina.exe` 和可执行文件名。

## 写题小抄

- 变量：`let count:Int=0;` 是不可变局部绑定。表达式最后一个值
  是函数或代码块的结果，不用 `return`。
- 单状态循环：`while i:Int=0;i<n { i+1 }` 返回最终状态。
  循环体里可用 `let saved:Bool=array.set(...);` 产生明确副作用。
  不要写 `i++`、`i=...`、隐式多状态更新等尚不存在的语法。
- 固定 Array：`let a=array.new(n,0);`，`array.get(a,i)`、
  `array.set(a,i,x)`、`array.len(a)`；下标从 0 开始。Vec 另有
  `vec.push/pop`，可以增长，并与固定 Array 分开。
- 普通遍历：`for item in a { body }` 执行每个元素一次并返回访问
  次数；体的 Int/Bool/Bytes 值被忽略，false 不代表 break。
  累计值用 `for item in a with total:Int=0 { next: total+item }`。
  目前仅支持本地构造器可证的 Array/Vec 及可证别名；Vec 遍历本身
  禁止增删，但可 set 元素。未知 `Ref` 参数可用对应
  `array.len/get` 的索引循环，不要假称它能直接 foreach。
- 集合：常见精确调用可省略 imports；构造器可省略局部 `Ref`
  标注，函数参数仍要写 `a:Ref`。Map/Set 使用 Int 元素/键值，
  没有通用泛型、容器字面量、嵌套容器或自动名义类型检查。
- 错误：正常缺失先用 `contains`、`len` 等普通条件；越界和
  溢出仍硬失败。用 `assert(condition,"短消息")` 报明确的用户
  失败，不用故意制造一个异常，也没有通用 try/catch。
- 输入输出：只在显式 `run-stdio` 中声明 `io.read_int` 和
  `io.write`，不要假设默认能读文件、网络或 stdin。标准输出只
  有显式写出的字节，不附加 `main` 返回值。

这里仍有普通语言使用上的缺口：没有列表字面量，示例需几次
`array.set` 填入测试数据；目前只有单循环状态和专门的 fold，
多状态算法需要明确局部容器或有限递归；BFS 因没有嵌套容器表
先采用标准邻接矩阵而非链式邻接表。没有假造 Java/C++ 语法、
隐藏哨兵、多状态赋值或完整 native 支持。

## 继续已有模板（不重复实现）

| 要做的事 | 已有真实程序 |
|---|---|
| A+B / stdin 读取整数、stdout 输出 | [a-plus-b.bina](../io/a-plus-b.bina)，[运行说明](../io/README.md) |
| 栈 / 括号匹配 | [brackets.bina](../collections/brackets.bina) |
| 质数判定 / 取模 | [primes.bina](../collections/primes.bina) |
| HashMap 计数 / 频次 | [frequency.bina](../collections/frequency.bina) |
| Array / Vec fold | [array-fold.bina](../collections/array-fold.bina)、[vec-fold.bina](../collections/vec-fold.bina) |
| 文本解析 / 格式化 | [text.bina](../collections/text.bina) |

A+B 仍直接用现有 A+B 源码，不另写一套分词器：

```sh
target/debug/bina store-file examples/io/a-plus-b.bina add.bnet
target/debug/bina package-compile-ir add.bnet add.bpk
printf '3 5\n' | target/debug/bina run-stdio add.bpk
# 8（恰好一行，无 main 返回值附加）
```

## 给 AI 或第一次写 Bina 的人

先挑最接近的样例，替换输入和实际业务逻辑；每次改变先运行
源程序，再用同一源码验 checked 包。不要根据其他语言经验
擅自增加语法、泛型、外部权限和 native 能力。有关正式接口见
[标准容器](../../docs/STANDARD-COLLECTIONS.md)、
[错误处理](../../docs/ERRORS.md)、[受控 IO](../io/README.md)。
这组模板的客观验收入口是：

```sh
cargo test --locked -p binary-grammar-exp --test algorithm_templates
```

它逐一验证六个真实源码、直接 checked 包和实际存图再编译包；
纯 GCD/bit-flags 真正构建运行 Rust AOT，其他宿主容器逐个确认
native 拒绝；另有 GCD 输入约束失败和既有 A+B 的真实 stdin 管道。
