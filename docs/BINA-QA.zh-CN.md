# 从 A+B 到二元网络：贝贝与 Bina 的二十问

[English](BINA-QA.md)

**共同作者与设计贡献者：贝贝（Beibei），Bina 发起人的侄子，初三学生、OI 编程爱好者。**

2026 年 12 月 25 日凌晨，贝贝从最基础的竞赛编程问题出发，与 Dot 讨论如何理解和使用 Bina。我们把这次讨论整理为问答，保留提问的顺序和质疑，合并相邻追问、删除无关内容；回答经后续讨论和实际候选测试更新，不是逐字聊天记录。文中的示例、测试结果以独立开发候选为准，不代表当前公开预览均已提供这些能力。

**怎样读代码：** 标注「公开预览」的代码使用公开仓库已有语法；标注「开发候选」的示例来自或对应独立候选（部分需要 `bina run-collections` 或其他专用执行路径），不是当前 GitHub main 的功能承诺。「设计示意」只是解释关系或算法，并非可以交给编译器的源码。示例中的输出、复杂度和边界均针对所示程序。

## 1. 总结下 Bina 特性和独特特点。

**答：** Bina 是以二元关系为基础的编程语言，目标是把程序、数据、类型、事件和持久化放进同一套模型。稳定的节点身份和无标签、有方向的二元连接是基础；文本、索引和物理存储布局是派生表达。它尤其适合关系密集的业务，减少重复的对象、ORM 和数据库映射。

**设计示意（不是源码）：** 同一件事物可以参与多种关系，身份不变。

```text
Product:42 ──→ Stock:7
Stock:7 ──→ Available
Order:9 ──→ Product:42
```

## 2. 举举例子呢？

**答：** 想象商城：商品与库存、订单与商品、订单与请求标识都是真实关系。库存保留与订单创建需要在同一事务中成功或回滚。关系由同一模型管理，不等于不需要业务规则。

**设计示意：** 库存已被订单占用时，不允许再次分配。把两个写入放在同一事务内，而不是把两条独立命令当作事务。

```text
read Stock:7 → Available
validate request
atomic commit: Stock:7 → Reserved; Order:9 → Stock:7
on failure: neither write persists
```

## 3. 写一份小学二年级都能看懂的特点概览，可对比 C++、JS。

**答：** 把事物想成积木，把关系想成连接积木的绳子。通常 C++ 和 JavaScript 的应用需要自己选择存储方案、定义对象并映射到持久化数据；Bina 希望直接描述这些关系并管理变化。C++ 擅长精细控制，JavaScript 擅长 Web，Bina 要证明关系原生的方式能更省事；不是说其他语言做不到。

**举个小例子：** 三个语言都能把 3 和 5 加起来。区别不在算术，而在 Bina 希望把程序与数据关系放在同一语义网络中。

```cpp
int sum = 3 + 5;
```

```javascript
const sum = 3 + 5;
```

```bina
fn main()->Int { 3+5 }
```

Bina：公开预览，返回 8。

## 4. 继续深入，举实际例子，对比三个语言分别如何处理并给出优势。

**答：** 以小商城为例，典型 C++/JS＋SQLite 方案会定义商品和库存对象、数据库表、查询以及事务，优秀的库或 ORM 可以减少代码。Bina 的开发样板将库存属于商品、订单状态等写为关系，按授权查询并把库存更新和订单创建作为一笔原子操作。样板验证通过不等于生产规模或性能已经优于其他语言。

**实际小任务：** 初始库存 5，购买 3 件，输出剩余 2；购买非法或超库存返回 -1。三个版本表达同一个纯计算规则，均不假称已经保存订单。

**C++（可独立编译运行）**

```cpp
#include <iostream>
int main() {
    int stock = 5, quantity = 3;
    std::cout << (quantity > 0 && stock >= quantity
        ? stock - quantity : -1) << '\n';
}
```

**JavaScript**

```javascript
const stock = 5, quantity = 3;
console.log(quantity > 0 && stock >= quantity
    ? stock - quantity : -1);
```

**Bina（公开预览）**

```bina
fn remaining_stock(quantity:Int,stock:Int)->Int {
    if quantity>0 && stock>=quantity { stock-quantity } else { 0-1 }
}
fn main()->Int { remaining_stock(3,5) }
```

公开仓库的 [订单规则](../examples/order-system/order.bina) 还定义了价格、付款和取消。真正的关系化商城候选在授权事务中操作商品、库存和订单。下面截取候选程序的完整核心函数及引用导入；它需要商城声明、授权存储和输入，不能作为无参数的普通脚本运行。返回 0=无库存，1=成功，2=重复请求，3=冲突。

```bina
import refs.input(index:Int)->Ref;
import refs.named(name:Bytes)->Ref;
import refs.get(owner:Ref,field:Bytes)->Ref;
import refs.count(field:Ref,value:Ref)->Int;
import refs.select(field:Ref,value:Ref,ordinal:Int)->Ref;
import refs.find(field:Ref,value:Ref)->Ref;
import refs.set(owner:Ref,field:Bytes,value:Ref)->Bool;
import refs.create(f1:Bytes,v1:Ref,f2:Bytes,v2:Ref,f3:Bytes,v3:Ref,f4:Bytes,v4:Ref)->Ref;

fn main()->Int {
    let product:Ref=refs.input(1);
    let request:Ref=refs.input(2);
    let request_field:Ref=refs.named("request");
    if refs.count(request_field,request)>0 {
        let previous:Ref=refs.find(request_field,request);
        if refs.get(previous,"order-product")==product { 2 } else { 3 }
    } else {
        let field:Ref=refs.named("stock-product");
        let available:Ref=refs.named("available");
        let n:Int=refs.count(field,product);
        let i:Int=while k:Int=0;if k<n {
            refs.get(refs.select(field,product,k),"stock-status")!=available
        } else { false } { k+1 };
        if i==n { 0 } else {
            let unit:Ref=refs.select(field,product,i);
            let ok:Bool=refs.set(unit,"stock-status",refs.named("reserved"));
            if ok {
                let order:Ref=refs.create("order-product",product,"unit",unit,"request",request,"order-status",refs.named("open"));
                1
            } else { 0 }
        }
    }
}
```

候选商城实际验证（需要该候选完整的示例目录；不要运行在已有生产存储上）：

```sh
D=mall-qa-store
bina app examples/order-system/mall.bapp "$D" init
bina app examples/order-system/mall.bapp "$D" stock tea
bina app examples/order-system/mall.bapp "$D" reserve tea req-a
bina app examples/order-system/mall.bapp "$D" reserve tea req-a
bina app examples/order-system/mall.bapp "$D" orders
bina app examples/order-system/mall.bapp "$D" stock tea
```

实测顺序：初始化、库存 2、创建成功、重复请求不再创建、订单数 1、库存 1。C++ 和 JS 也可以使用数据库事务实现这些保证；Bina 的探索是把对象身份、关系、业务规则和事务存储统一起来，让程序不必反复维护 ORM 映射。这个示例说明表达方式，并不构成三个语言性能的跑分。

## 5. 没明白一个只表达关系的语言如何通用编程甚至如何图灵完备。

**答：** 静态关系不足以构成通用计算，还必须有执行规则。可以用链表示非负整数，增加、减少、判断零并条件跳转，再允许重复，就能构想一个双计数器机器。在无界资源的理论模型中它是图灵完备的。这个构造解释可行性，不是 Bina 已有形式化证明；当前实际运行受资源限制。

**设计示意：** 数字 3 可以是一条包含三段的链；移除末端代表减一。以下公开预览代码演示反复减一，返回 0；它并不是完整的双计数器机。

```text
zero → one → two → three
dec(three) → two
zero?(zero) → true
```

```bina
fn main()->Int {
    while n:Int=3; n>0 { n-1 }
}
```

## 6. 图论？看着有点像啊。

**答：** 确实，图是很好的理解入口。但图论研究结构，图数据库查询和存储结构，Bina 的目标还包括使用规则执行并改变关系网络。易读的带名字关系只是示意，底层是无标签有向连接。

**设计示意（非 Bina 语法）：** 程序关心可用库存的关系变化，而不要求原始节点改变身份。

```text
before: StockUnit → Available
after:  StockUnit → Reserved
        Order → StockUnit
```

## 7. 用 Bina 写个 A+B Problem 看看。无需执行，只要解释如何运作。

**答：** 例如函数返回 a+b，再从 main 调用 add(3,5)，结果为 8。参数、表达式、调用等可以由关系表达，不需要人工逐边连接。下面是公开仓库已有的函数形式；完整竞赛标准输入输出则属于后续开发候选。

```bina
fn add(a:Int,b:Int)->Int { a+b }
fn main()->Int { add(3,5) }
```

上面的函数写法对应公开仓库的 [functions.bina](../examples/binary-programming/functions.bina)。若要严格做 OI 输入输出题，下面是**开发候选**中的真实代码（读两个整数并输出和及换行）。

```bina
import io.read_int()->Int;
import io.write(data:Bytes)->Int;

fn main()->Int {
    let a:Int=io.read_int();
    let b:Int=io.read_int();
    io.write(byte_push(int.format(a+b),10))
}
```

候选中将它保存为 add.bina，然后运行：

```sh
bina store-file add.bina add.bnet
bina package-compile-ir add.bnet add.bpk
printf '3 5\n' | bina run-stdio add.bpk
```

输出：8。需要候选的标准 IO 功能。

## 8. 写一个简单的分支，判断字母大小写。输入输出接口不重要。

**答：** 这里输入 ASCII 整数编码，返回 1 表示大写、2 表示小写、0 表示其他字符。条件有两个分支，执行根据当前值选一个。

```bina
fn classify(c:Int)->Int {
    if c<65 {0} else {
        if c<91 {1} else {
            if c<97 {0} else {
                if c<123 {2} else {0}
            }
        }
    }
}
fn main()->Int { classify(97) }
```

例如 classify(65) 返回 1，classify(97) 返回 2，classify(48) 返回 0。这里仅处理 ASCII，非 Unicode 全量字母分类。

## 9. 循环，写一个朴素 O(√n) 的判断质数。

**答：** 从 2 开始试除；candidate<=n/candidate 避免 candidate*candidate 溢出。找到因子即停止，若超过平方根则为质数。昨晚的讨论暴露了真正的除法和取余尚缺失，随后开发候选已补齐并验证。下面是候选已验证样例中的函数。

```bina
fn is_prime(n:Int)->Bool {
    if n<2 {false} else {
        let d:Int=while (candidate:Int=2;
            candidate<=n/candidate && n%candidate!=0) {
            next: candidate+1
        };
        d>n/d
    }
}
```

将下面的 main 接到上面的 is_prime 之后即可作为候选的完整程序；97、2 为质数，91、1 不是。

```bina
fn main()->Bool {
    is_prime(97) && is_prime(2) &&
    is_prime(91)==false && is_prime(1)==false
}
```

期望 true；最坏试除次数 O(√n)，额外空间 O(1)，不计解释器自身开销。

## 10. 等下，这个没看懂，循环在哪？为什么可以将循环赋值给变量？

**答：** while 的初始状态是 d=2，条件 d<5，每次 next 产生新状态。状态变为 2、3、4、5，退出时返回 5。赋给 x 的是结果而不是循环本身。

```bina
let x:Int=while (d:Int=2; d<5) {
    next: d+1
};
```

完整的候选程序如下，结果 5。

```bina
fn main()->Int {
    let x:Int=while (d:Int=2; d<5) { next: d+1 };
    x
}
```

## 11. 那好像不太直观啊，看不出来循环体了。

**答：** 这个批评成立。旧写法把下一状态隐含在循环体结果里。后来候选加入括号和明确 next:，保留旧语义；人和 AI 都不该为了理解普通循环付出额外成本。

对照：**公开预览的旧写法**（循环体的值就是下一状态，返回 5）。

```bina
fn main()->Int {
    while d:Int=2; d<5 { d+1 }
}
```

**开发候选的新写法**（明确标出 next，结果仍为 5）。

```bina
fn main()->Int {
    while (d:Int=2; d<5) { next: d+1 }
}
```

## 12. 写一个朴素判断括号匹配问题（如 ([)] 不匹配），简单栈问题。

**答：** 栈是后进先出。遇到左括号 push；遇到右括号，栈空则失败，否则 pop，检查是否配对；结束时必须栈空。([)] 在右圆括号时与栈顶的 [ 不匹配。逻辑上可以用 previous 关系表示栈，实际候选可利用本地 Vec 实现 O(n) 扫描、O(n) 最坏辅助空间。这是现阶段的本地容器，不会假称它已从网络动态演进。

以下是**开发候选**的实际栈实现。完整 main 覆盖配对、空串、普通字符、交叉括号、孤立右括号和未闭合左括号，运行 `bina run-collections brackets.bina` 期望 true。

```bina
import vec.new()->Ref;
import vec.len(v:Ref)->Int;
import vec.push(v:Ref,value:Int)->Bool;
import vec.pop(v:Ref)->Int;

fn balanced(text:Bytes)->Bool {
    let stack:Ref=vec.new();
    let end:Int=byte_len(text);
    let pos:Int=while (i:Int=0; i>=0 && i<end) {
        next: let c:Int=byte_at(text,i);
        if c==40 || c==91 || c==123 {
            let ok:Bool=vec.push(stack,c);
            if ok {i+1} else {0-1}
        } else {
            if c==41 || c==93 || c==125 {
                if vec.len(stack)==0 {0-1} else {
                    let opening:Int=vec.pop(stack);
                    if (opening==40 && c==41) || (opening==91 && c==93) || (opening==123 && c==125) {i+1} else {0-1}
                }
            } else {i+1}
        }
    };
    pos==end && vec.len(stack)==0
}
fn main()->Bool {
    balanced("([{}])") && balanced("") && balanced("a(b[c])") &&
    balanced("([)]")==false && balanced(")")==false && balanced("(((")==false && balanced("{]")==false
}
```

## 13. 一个字都看不懂，写注释解释如何运作。

**答：** 这是有用的提醒：原始回答让一个栈也要手工连边，增加了理解成本。读到 ( 时栈为 [(]，读到 [ 后变成 [(, []；读到 ) 时检查最后一个 [，失败。普通代码应该直接表达 push/pop，示例要给出过程和边界，不要求读者脑补底层网络。

给上面的真实代码配上逐步注释（**算法示意，不是 Bina 源码**）：

```text
stack = []                         # 空栈
for each character c:
    if c 是左括号: push(c)          # 记录尚未配对的左括号
    else if c 是右括号:
        if stack 为空: return false # 没有左括号可配对
        opening = pop()            # 最近的左括号
        if 不成对: return false
return stack 为空                   # 不能有遗留的左括号
```

真实候选用 ASCII 值 40/41、91/93、123/125 表示三类括号；i=-1 是错误退出标记，并不是数组下标。

## 14. 链表本质是一张图，那整个语言的数据结构一共就只有图？怎么弄 O(1) 点改点查、O(N) 区改区查点增点删的结构？

**答：** 逻辑表达统一为关系，物理存储不必一律用边遍历。动态数组是典型例子：连续内存、固定宽度元素支持 O(1) 下标读写；读写 k 个元素 O(k)；中间插入删除最坏 O(N)。尾部追加通常摊销 O(1)。高效结构是可替换布局和操作规律，必须维护原有身份、关系和行为。

**开发候选：** 固定数组点改、点查（结果 7）。

```bina
fn main()->Int {
    let a=array.new(4,0);
    let changed:Bool=array.set(a,1,7);
    array.get(a,1)
}
```

中间插删则需要动态数组搬移元素，下面是**算法示意**；不是声称候选已提供通用 insert/erase API。

```text
[10, 20, 30] sum(0..2) → 30
[10, 20, 30] add(1..3, 5) → [10, 25, 35]
[10, 20, 30] insert(1, 99) → [10, 99, 20, 30]
[10, 99, 20, 30] erase(1) → [10, 20, 30]
get(1) → 20
```

这里区间使用左闭右开形式，sum(0..2) 读取两个位置，add(1..3,5) 修改两个位置。

## 15. 每一个数据结构都要通过一张图作为底层去构建，是不是有点傻？能不能像 STL 一样实现常见数据结构？

**答：** 应该。常用的数组、列表、Map、Set、队列等应用可复用标准库，不应该每次手工画图。最初的回答建议直接复用 Rust 容器；这可以作为阶段性实现，却不是长远边界。Bina 的目标是从二元关系中的规律长出高效布局及可复用操作，由 Bina 自己定义，再由最小安全的底层能力执行。

**开发候选：** 无需每次写图，直接组合 array、vec 和 queue；下面是候选的真实标准前置库样例，结果 12。

```bina
fn main()->Int {
    let a=array.new(3,0);
    let changed:Bool=array.set(a,1,12);
    let values=vec.new();
    let pushed:Bool=vec.push(values,array.get(a,1));
    let q=queue.new();
    let sent:Bool=queue.push(q,vec.pop(values));
    if changed && pushed && sent {queue.pop(q)} else {0}
}
```

## 16. 循环体要直观，还需要常用模板和语法糖，不能每个都画图。

**答：** 同意。普通问题应写得简单；专业关系操作才显式表达关系。候选补入常用容器、直观循环、免显式 import 和一组真实算法样例。它们目前是具体类型和受控运行路径，不是完整泛型 STL。

**开发候选：** 下面是固定数组更新并累加的实际样例。循环体只有 next，三个元素 4、5、4 的总和为 13。

```bina
fn main()->Int {
    let values=array.new(3,4);
    let updated:Bool=array.set(values,1,5);
    for item in values with total:Int=0 { next: total+item }
}
```

## 17. 既需要 Rust 的安全保证，也需要像 C++ 这样的灵活性调用，怎样平衡？

**答：** 普通用户不应每天说服编译器。能静态证明的错误提前拒绝，其余在运行时安全检查；保持内存、类型、引用、权限和事务安全，明确资源耗尽等错误。底层物理布局可灵活优化，不应以未定义行为、越权或数据损坏换取便利。这是设计原则，尚不是所有安全能力均已实现的承诺。

**开发候选：** 下面故意越界。数组长度为 3，合法下标 0、1、2；程序应报告错误，而不是返回垃圾值或破坏其他内存。对数据库的授权与写入检查同样不能由优化跳过。

```bina
fn main()->Int {
    let values=array.new(3,0);
    array.get(values,3)
}
```

## 18. 别光我让你写什么你就补什么。数组这种基础结构总归得有吧，整数运算居然没有写完吗？

**答：** 这是对研发优先级的纠正。语言基本能力应该系统盘点与测试，而不是逐题补漏洞。后续独立开发候选补入整数除法、余数、一元和位运算、数组、文本处理、标准输入输出等；应明确不同执行模式支持范围，不假称全功能原生编译。

**开发候选：** 一个最小算术自检程序，期望 true。测试除法、余数、位移、按位与或以及负数。溢出和除零不能被当作普通有效值。

```bina
fn main()->Bool {
    17/5==3 && 17%5==2 && (1<<3)==8 &&
    (6&3)==2 && (6|3)==7 && (0-7)==-7
}
```

## 19. Map 是啥？Map 是红黑树还是哈希表？两种都可以。Set 和队列也是基础。

**答：** Map 是键到值的抽象。HashMap 通常平均 O(1)，有序 TreeMap 查改通常 O(log N) 并支持范围查询，树也并非只能用红黑树。候选有相应本地容器，取舍由实际访问模式决定。长期目标是让这些抽象和实现可以在 Bina 中自己定义和演进，而非把算法锁在 Rust 里。

**开发候选：** 同一段代码使用 HashMap、TreeMap、HashSet 和 FIFO 队列，期望 true。HashMap 按键读值；TreeMap 查询不小于 8 的最小键 20；Set 拒绝重复；队列先弹出 10。接口是阶段性标准容器，不代表这些底层结构已全部由 Bina 自举。

```bina
fn main()->Bool {
    let h=hashmap.new();
    let a:Bool=hashmap.set(h,7,42);
    let t=treemap.new();
    let b:Bool=treemap.set(t,7,42);
    let c:Bool=treemap.set(t,20,99);
    let s=hashset.new();
    let d:Bool=hashset.insert(s,7);
    let duplicate:Bool=hashset.insert(s,7);
    let q=queue.new();
    let e:Bool=queue.push(q,10);
    let f:Bool=queue.push(q,20);
    a && b && c && d && !duplicate && e && f &&
    hashmap.get(h,7)==42 && treemap.lower_bound(t,8)==20 &&
    hashset.contains(s,7) && queue.pop(q)==10
}
```

## 20. 基本数组为什么没有遍历语法？

**答：** 应该有。后来候选验证了固定数组与动态 Vec 的 foreach，也支持显式累加状态。例如为三个初始值为 4 的元素求和，结果 12。遍历不会为了方便就复制整份数据；动态 Vec 迭代期间禁止结构性修改自身的长度，普通更新按规则执行。

```bina
fn main()->Int {
    let values=array.new(3,4);
    for item in values with total:Int=0 { next: total+item }
}
```

动态 Vec 也可遍历。**开发候选：** 两个元素 3、5 相加，返回 8。

```bina
fn main()->Int {
    let values=vec.new();
    let a:Bool=vec.push(values,3);
    let b:Bool=vec.push(values,5);
    for item in values with total:Int=0 { next: total+item }
}
```

## 讨论之后：我们共同决定的方向

贝贝让项目重新重视通用编程的地基。发起人随后提出：二元网络不仅要能表达对象、类和方法，还要能**从关系中发现规律，长出高效结构，并继续演进**。这不是先固定一种物理容器再将世界强行装进去；数据规律和行为规律可以互相促进，方法是可复用的规律。

常用结构直接做好，特殊结构按真实需求由开发者或 AI 贡献。目标是 Bina 自己定义高效布局和操作，经验证后在运行时加载，新增结构不必重编 Rust 宿主；热点可进一步单独编译优化。AI 提议，确定性系统验证身份、业务含义、权限、事务和性能收益。原关系是权威，派生布局可以安全变更或退回。这个动态演进目标尚未实现。

首个试验选取正式商城样板中反复扫描的“商品→可用库存单元”查询结构。原扫描路径是正确性基准；要验证布局变化仍保持正确关系、并发、防超卖、回滚和恢复，再比较真实成本。AI Studio 的文本与网络视图应对应同一份程序，而不是两个副本。

相关研究： [Links Platform](https://github.com/linksplatform) 的二元存储、[GP 2](https://github.com/UoYCS-plasma/GP2) 的图编译器、[LMNtal](https://github.com/lmntal/lmntal-compiler) 的层次图重写、[Neva](https://github.com/nevalang/neva) 的图数据流编译。它们各有可借鉴之处；我们不宣称全球首创或已有结果领先。

截至此次整理，独立基础候选的完整回归为 294 项 Rust 通过、0 失败、3 项既有忽略，Node 12/12，21 个真实样例经验证。候选仍需正式集成和发布验收，不是当前公开版本的测试承诺。

欢迎继续提出反例、贡献结构和方法。与其穷尽所有容器，不如把真正用到的做对、做快、做成别人可以复用的成果。参见[设计初衷](DESIGN.zh-CN.md)、[语言参考](LANGUAGE.md)、[贡献指南](../CONTRIBUTING.md)。
