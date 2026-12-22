const items = ['apple', 'pear', 'plum'];
if (process.argv.includes('--json')) console.log(JSON.stringify(items));
else for (const item of items) console.log(item);
