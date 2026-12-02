use lru::LruCache;

#[test]
fn evicts_least_recently_used() {
    let mut c = LruCache::new(2);
    c.put("a", 1);
    c.put("b", 2);
    assert_eq!(c.get(&"a"), Some(&1));
    c.put("c", 3);
    assert_eq!(c.get(&"b"), None);
    assert_eq!(c.get(&"a"), Some(&1));
    assert_eq!(c.get(&"c"), Some(&3));
    assert_eq!(c.len(), 2);
}

#[test]
fn update_refreshes_and_replaces() {
    let mut c = LruCache::new(2);
    c.put(1, "one".to_string());
    c.put(2, "two".to_string());
    c.put(1, "uno".to_string());
    c.put(3, "three".to_string());
    assert_eq!(c.get(&2), None);
    assert_eq!(c.get(&1).map(|s| s.as_str()), Some("uno"));
    assert_eq!(c.len(), 2);
}

#[test]
fn eviction_order_over_time() {
    let mut c = LruCache::new(3);
    for i in 0..3 {
        c.put(i, i * 10);
    }
    c.get(&0);
    c.put(3, 30); // evicts 1
    c.put(4, 40); // evicts 2
    assert_eq!(c.get(&1), None);
    assert_eq!(c.get(&2), None);
    assert_eq!(c.get(&0), Some(&0));
    assert_eq!(c.get(&3), Some(&30));
    assert_eq!(c.get(&4), Some(&40));
}

#[test]
fn zero_capacity_and_empty() {
    let mut c: LruCache<i32, i32> = LruCache::new(0);
    assert!(c.is_empty());
    c.put(1, 1);
    assert_eq!(c.len(), 0);
    assert_eq!(c.get(&1), None);
    let mut d: LruCache<i32, i32> = LruCache::new(1);
    assert!(d.is_empty());
    d.put(1, 1);
    assert!(!d.is_empty());
    d.put(2, 2);
    assert_eq!(d.len(), 1);
    assert_eq!(d.get(&1), None);
}
